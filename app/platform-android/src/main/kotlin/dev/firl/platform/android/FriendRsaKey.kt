package dev.firl.platform.android

import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.UserNotAuthenticatedException
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.spec.RSAKeyGenParameterSpec
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey

/** The outcome of one friend-side operation, for the friend's screen. */
sealed interface FriendAnswer {
    /** The result. Never log it. */
    class Done(val output: ByteArray) : FriendAnswer
    /** The person dismissed the prompt. */
    data object Cancelled : FriendAnswer
    /** The prompt timed out. Ask the person to try again. */
    data object TimedOut : FriendAnswer
    /** The phone has no screen lock: a recovery friend needs one. */
    data object NoScreenLock : FriendAnswer
    /** Something else failed; [reason] is for the screen, never the data. */
    class Failed(val reason: String) : FriendAnswer
}

/**
 * A friend's RSA key for recovery (ADR 0069), one per enrolment or move, and the
 * owner's HMAC key. The core names each friend key with an opaque id (never the
 * owner's key), so a friend can briefly hold an old and a new key for one owner.
 *
 * Limits (set by the core thread, 2026-12-22): in the TEE, never StrongBox
 * (ADR 0069: RSA decryption failed often there on some phones); decrypt only, no
 * padding, e = 65537, 2048 bits; user authentication required. An unlock is
 * needed for every use, on every phone that can keep a piece. Android 9 and 10
 * need a strong fingerprint for that; without one the phone refuses (ADR 0069).
 * A new fingerprint doesn't invalidate either key.
 *
 * Operations that need an unlock queue a [FriendPrompts] request and return;
 * the answer comes to the callback once. Nothing here logs or returns a result
 * except through that callback.
 */
object FriendRsaKey {
    private const val PREFIX = "firl.friend.rsa."
    private const val OWNER_HMAC_ALIAS = "firl.owner.hmac"

    /** Made and deleted by [perUseKeyWorks]. */
    private const val PROBE_ALIAS = "firl.probe.peruse"

    /** An owner on Android 9 or 10 can set up their own recovery with a strong fingerprint. */
    const val TOO_OLD = "This phone is too old to set up recovery: it needs Android 11, or a strong fingerprint on Android 9 or 10."

    /** A friend who is too old can't keep a piece for someone else, whatever the fingerprint. */
    const val TOO_OLD_FRIEND = "This phone is too old to keep a recovery piece for a friend: it needs Android 11 or later. Choose another friend."

    /** Name of the key for [keyId] in the Keystore. */
    fun alias(keyId: String): String = PREFIX + keyId

    /**
     * Makes the key for [keyId] if it doesn't exist, with [attestationChallenge]
     * from the core, and returns its public key (DER, X.509). [strongBiometric]
     * says whether the phone has a strong biometric enrolled.
     */
    fun create(keyId: String, attestationChallenge: ByteArray, strongBiometric: Boolean): ByteArray {
        val name = alias(keyId)
        if (!keyStore().containsAlias(name)) {
            val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, "AndroidKeyStore")
            generator.initialize(rsaSpec(name, attestationChallenge, strongBiometric))
            generator.generateKeyPair()
        }
        return keyStore().getCertificate(name).publicKey.encoded
    }

    /** The attestation chain of the key for [keyId], leaf first, DER. Empty if there is no key. */
    fun attestationChain(keyId: String): List<ByteArray> =
        keyStore().getCertificateChain(alias(keyId))?.map { it.encoded }.orEmpty()

    /**
     * Decrypts [blinded] with the key for [keyId] (RSA, no padding: the raw
     * operation the blind signature needs). One unlock per use. Answers [onAnswer] once.
     */
    fun decrypt(
        context: Context,
        keyId: String,
        blinded: ByteArray,
        strongBiometric: Boolean,
        onAnswer: (FriendAnswer) -> Unit,
    ) {
        val keyguard = context.getSystemService(KeyguardManager::class.java)
        if (keyguard?.isDeviceSecure != true) {
            onAnswer(FriendAnswer.NoScreenLock)
            return
        }
        val once = Once(onAnswer)
        if (friendTooOld()) {
            once.answer(FriendAnswer.Failed(TOO_OLD_FRIEND))
            return
        }
        val cipher = try {
            rsaCipher(keyId)
        } catch (e: KeyPermanentlyInvalidatedException) {
            once.answer(FriendAnswer.Failed("this friend key is gone: the owner must choose a new friend"))
            return
        } catch (e: Exception) {
            once.answer(FriendAnswer.Failed("no friend key for this owner"))
            return
        }
        FriendPrompts.enqueue(
            FriendPrompts.Request.Biometric(
                title = "Help a friend recover",
                description = "Confirm to answer one recovery request",
                crypto = BiometricPrompt.CryptoObject(cipher),
                onUsed = { crypto ->
                    once.answer(
                        try {
                            FriendAnswer.Done(crypto.cipher?.doFinal(blinded) ?: throw IllegalStateException("no cipher"))
                        } catch (e: Exception) {
                            FriendAnswer.Failed("the key could not decrypt: ${e.javaClass.simpleName}")
                        },
                    )
                },
                onFailed = { code -> once.answer(fromPromptError(code)) },
            ),
        )
    }

    /**
     * HMAC-SHA-256 of [input] under the owner's key, one unlock per use. Answers once.
     */
    fun hmac(
        context: Context,
        input: ByteArray,
        strongBiometric: Boolean,
        onAnswer: (FriendAnswer) -> Unit,
    ) {
        val keyguard = context.getSystemService(KeyguardManager::class.java)
        if (keyguard?.isDeviceSecure != true) {
            onAnswer(FriendAnswer.NoScreenLock)
            return
        }
        val once = Once(onAnswer)
        if (ownerTooOld(strongBiometric)) {
            once.answer(FriendAnswer.Failed(TOO_OLD))
            return
        }
        val mac = try {
            hmacInstance()
        } catch (e: KeyPermanentlyInvalidatedException) {
            once.answer(FriendAnswer.Failed("the owner's key is gone: the words must be set up again"))
            return
        } catch (e: Exception) {
            once.answer(FriendAnswer.Failed("no owner key on this phone"))
            return
        }
        FriendPrompts.enqueue(
            FriendPrompts.Request.Biometric(
                title = "Set up or resume words recovery",
                description = "Confirm to use the phone's key",
                crypto = BiometricPrompt.CryptoObject(mac),
                onUsed = { crypto ->
                    once.answer(
                        try {
                            FriendAnswer.Done(crypto.mac?.doFinal(input) ?: throw IllegalStateException("no mac"))
                        } catch (e: Exception) {
                            FriendAnswer.Failed("the owner's key could not run: ${e.javaClass.simpleName}")
                        },
                    )
                },
                onFailed = { code -> once.answer(fromPromptError(code)) },
            ),
        )
    }

    /**
     * Makes the owner's HMAC key, once per phone (ADR 0069): HMAC-SHA-256 in the
     * TEE, one unlock per use. Needs no prompt.
     */
    fun createOwnerHmac(strongBiometric: Boolean) {
        if (keyStore().containsAlias(OWNER_HMAC_ALIAS)) return
        val builder = KeyGenParameterSpec.Builder(OWNER_HMAC_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setIsStrongBoxBacked(false)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(false)
        if (ownerTooOld(strongBiometric)) throw IllegalStateException(TOO_OLD)
        // One unlock per use, on every phone that can keep a piece (see ownerTooOld).
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setUserAuthenticationParameters(
                0,
                KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
            )
        }
        KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore").apply {
            init(builder.build())
            generateKey()
        }
    }

    /**
     * Android 9 and 10: whether the keystore makes a key that needs a fingerprint for each use. It
     * refuses when no fingerprint is enrolled. A sensor the secure chip doesn't trust still passes
     * here and fails at the first unlock, which no call on these versions can tell beforehand.
     */
    fun perUseKeyWorks(): Boolean = try {
        val spec = KeyGenParameterSpec.Builder(PROBE_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(true)
            .build()
        KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore").apply {
            init(spec)
            generateKey()
        }
        val key = keyStore().getKey(PROBE_ALIAS, null) as SecretKey
        Mac.getInstance("HmacSHA256").init(key)
        true
    } catch (e: Exception) {
        false
    } finally {
        runCatching { keyStore().deleteEntry(PROBE_ALIAS) }
    }

    /** Deletes the key for [keyId] (the core's DeleteRsa, when a setup is erased). */
    fun delete(keyId: String) {
        keyStore().deleteEntry(alias(keyId))
    }

    /**
     * A friend's phone must be Android 11 or later (ADR 0069). The owner's own key on Android 9 or 10 needs a
     * strong fingerprint. No time window is used anywhere.
     */
    fun friendTooOld(): Boolean = Build.VERSION.SDK_INT < 30

    /** The owner's own recovery key: Android 9 and 10 need a strong fingerprint for one unlock per use. */
    fun ownerTooOld(strongBiometric: Boolean): Boolean = Build.VERSION.SDK_INT < 30 && !strongBiometric

    /** [ownerTooOld] for the phone as it is now. */
    fun ownerTooOld(): Boolean = Build.VERSION.SDK_INT < 30 && !perUseKeyWorks()

    private fun rsaCipher(keyId: String): Cipher {
        val key = keyStore().getKey(alias(keyId), null) as? PrivateKey
            ?: throw IllegalStateException("no friend key for this owner")
        return Cipher.getInstance("RSA/ECB/NoPadding").apply { init(Cipher.DECRYPT_MODE, key) }
    }

    private fun hmacInstance(): Mac {
        val key = keyStore().getKey(OWNER_HMAC_ALIAS, null) as? SecretKey
            ?: throw IllegalStateException("no owner key")
        return Mac.getInstance("HmacSHA256").apply { init(key) }
    }

    private fun fromPromptError(code: Int): FriendAnswer = when (code) {
        // The negative button (API 28 and 29) reports as a user cancel.
        BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
        BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> FriendAnswer.Cancelled
        BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT -> FriendAnswer.TimedOut
        else -> FriendAnswer.Failed("the unlock failed (code $code)")
    }

    /** Passes one answer on, and ignores any later one. */
    private class Once(private val onAnswer: (FriendAnswer) -> Unit) {
        private var answered = false

        @Synchronized
        fun answer(a: FriendAnswer) {
            if (answered) return
            answered = true
            onAnswer(a)
        }
    }

    private fun rsaSpec(name: String, attestationChallenge: ByteArray, strongBiometric: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(name, KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(2048)
            .setAlgorithmParameterSpec(RSAKeyGenParameterSpec(2048, RSAKeyGenParameterSpec.F4))
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setIsStrongBoxBacked(false)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(false)
            .setAttestationChallenge(attestationChallenge)
        // No refusal here: the core's attestation check on the owner's phone refuses a phone under Android 11
        // and says to choose another friend (the owner's screen shows it). The key is still made and attested.
        if (Build.VERSION.SDK_INT >= 30) {
            // One unlock per use; the phone's PIN counts on Android 11 and up.
            builder.setUserAuthenticationParameters(
                0,
                KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
            )
        }
        return builder.build()
    }

    private fun keyStore(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
}
