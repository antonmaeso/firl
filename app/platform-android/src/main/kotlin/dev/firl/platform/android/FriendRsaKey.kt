package dev.firl.platform.android

import android.app.Activity
import android.app.KeyguardManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.UserNotAuthenticatedException
import android.security.keystore.KeyProperties
import java.security.KeyPairGenerator
import java.security.spec.RSAKeyGenParameterSpec
import java.security.KeyStore
import java.security.PrivateKey
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey

/** The outcome of one friend-side decrypt, for the friend's screen. */
sealed interface FriendAnswer {
    /** The decrypted value. Never log it. */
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
 * A friend's RSA key for recovery (ADR 0069), one per enrolment or move. The
 * core names each key with an opaque id (never the owner's key), so a friend can
 * briefly hold an old and a new key for the same owner.
 *
 * Limits (set by the core thread, 2026-12-22): in the TEE, never StrongBox
 * (ADR 0069: RSA decryption failed often there on some phones); decrypt only, no
 * padding, e = 65537, 2048 bits; user authentication required. An unlock is
 * needed for every use, except on Android 9 and 10 without a strong biometric,
 * where the window is at most [FALLBACK_WINDOW_SECONDS]. A new fingerprint
 * doesn't invalidate the key, so a friend who adds a finger keeps the piece.
 *
 * [attestationChallenge] is the core's challenge, so the attestation says which
 * key this is. The check is not built here yet (the core's call is pending).
 *
 * Nothing here logs or returns the decrypted output; the operation itself
 * (decrypt under a prompt) is the caller's, through the cipher from [decryptCipher].
 */
object FriendRsaKey {
    private const val PREFIX = "firl.friend.rsa."

    /** The longest unlock window allowed, on Android 9 and 10 without a strong biometric. */
    const val FALLBACK_WINDOW_SECONDS = 5

    /** Name of the key for [keyId] in the Keystore. */
    fun alias(keyId: String): String = PREFIX + keyId

    /** Whether a key for [keyId] exists in the Keystore. */
    fun exists(keyId: String): Boolean = keyStore().containsAlias(alias(keyId))

    /**
     * Makes the key for [keyId] if it doesn't exist, with [attestationChallenge]
     * from the core, and returns its public key (DER, X.509). [strongBiometric]
     * says whether the phone has a strong biometric enrolled (Android 11 and up
     * always allow the phone's PIN; Android 9 and 10 don't, so the window is used there).
     */
    fun create(keyId: String, attestationChallenge: ByteArray, strongBiometric: Boolean): ByteArray {
        val name = alias(keyId)
        if (!keyStore().containsAlias(name)) {
            val generator = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, "AndroidKeyStore")
            generator.initialize(spec(name, attestationChallenge, strongBiometric))
            generator.generateKeyPair()
        }
        return keyStore().getCertificate(name).publicKey.encoded
    }

    /**
     * A cipher for decrypting one blinded value with this owner's key (RSA, no
     * padding, the raw operation the blind signature needs). Pass it to a
     * [android.hardware.biometrics.BiometricPrompt.CryptoObject] for the per-use
     * unlock; on the short window the unlock comes before the call instead.
     */
    fun decryptCipher(keyId: String): Cipher {
        val key = keyStore().getKey(alias(keyId), null) as? PrivateKey
            ?: throw IllegalStateException("no friend key for this owner")
        return Cipher.getInstance("RSA/ECB/NoPadding").apply { init(Cipher.DECRYPT_MODE, key) }
    }

    /**
     * Decrypts [blinded] with the owner's key under one unlock: a strong
     * fingerprint or face, or the phone's PIN on Android 11 and up. Calls
     * [onAnswer] on the main thread, once. The output is passed only there; it
     * is never logged. Cancel, timeout and a missing screen lock each get their
     * own answer, so the friend's screen can say what to do.
     *
     * The 5-second window for Android 9 and 10 without a strong biometric is not
     * built yet (it needs the phone's own credential check, which returns to the
     * activity), so there it answers [FriendAnswer.Failed] rather than guessing.
     */
    fun decrypt(
        activity: Activity,
        keyId: String,
        blinded: ByteArray,
        strongBiometric: Boolean,
        onAnswer: (FriendAnswer) -> Unit,
    ) {
        val keyguard = activity.getSystemService(KeyguardManager::class.java)
        if (keyguard?.isDeviceSecure != true) {
            onAnswer(FriendAnswer.NoScreenLock)
            return
        }
        if (windowSeconds(strongBiometric) > 0) {
            unlockWindow(activity, keyId, blinded, onAnswer)
            return
        }
        val cipher = try {
            decryptCipher(keyId)
        } catch (e: KeyPermanentlyInvalidatedException) {
            onAnswer(FriendAnswer.Failed("this friend key is gone: the owner must choose a new friend"))
            return
        } catch (e: Exception) {
            onAnswer(FriendAnswer.Failed("no friend key for this owner"))
            return
        }
        val executor = activity.mainExecutor
        var answered = false
        fun answer(a: FriendAnswer) {
            if (answered) return
            answered = true
            onAnswer(a)
        }
        val builder = BiometricPrompt.Builder(activity)
            .setTitle("Help a friend recover")
            .setDescription("Confirm to answer one recovery request")
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL,
            )
        } else {
            builder.setNegativeButton("Cancel", executor) { _, _ -> answer(FriendAnswer.Cancelled) }
        }
        builder.build().authenticate(
            BiometricPrompt.CryptoObject(cipher),
            CancellationSignal(),
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    val used = result.cryptoObject?.cipher
                    if (used == null) {
                        answer(FriendAnswer.Failed("the unlock gave no key"))
                        return
                    }
                    try {
                        answer(FriendAnswer.Done(used.doFinal(blinded)))
                    } catch (e: Exception) {
                        answer(FriendAnswer.Failed("the key could not decrypt: ${e.javaClass.simpleName}"))
                    }
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                    answer(
                        when (errorCode) {
                            // The negative button (API 28 and 29) reports as a user cancel.
                            BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
                            BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> FriendAnswer.Cancelled
                            BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT -> FriendAnswer.TimedOut
                            else -> FriendAnswer.Failed("the unlock failed (code $errorCode)")
                        },
                    )
                }
            },
        )
    }

    /**
     * The Android 9 and 10 path without a strong biometric: the phone's own
     * screen-lock check (PIN, pattern or password) opens the key's window of
     * [FALLBACK_WINDOW_SECONDS]. The answer comes back through [onActivityResult],
     * which the activity must forward. Only one request is pending at a time.
     */
    fun unlockWindow(
        activity: Activity,
        keyId: String,
        blinded: ByteArray,
        onAnswer: (FriendAnswer) -> Unit,
    ) {
        val keyguard = activity.getSystemService(KeyguardManager::class.java)
        val intent = keyguard?.createConfirmDeviceCredentialIntent(
            "Help a friend recover",
            "Confirm to answer one recovery request",
        )
        if (intent == null) {
            onAnswer(FriendAnswer.NoScreenLock)
            return
        }
        pending = PendingWindow(keyId, blinded, onAnswer)
        activity.startActivityForResult(intent, WINDOW_REQUEST)
    }

    /**
     * Passes on the result of [unlockWindow]. Returns true if the request was
     * this one (the caller stops there). A cancelled credential check answers
     * [FriendAnswer.Cancelled]; a passed one decrypts at once, inside the window.
     */
    fun onActivityResult(requestCode: Int, resultCode: Int): Boolean {
        if (requestCode != WINDOW_REQUEST) return false
        val waiting = pending ?: return true
        pending = null
        if (resultCode != Activity.RESULT_OK) {
            waiting.onAnswer(FriendAnswer.Cancelled)
        } else {
            waiting.onAnswer(decryptInWindow(waiting.keyId, waiting.blinded))
        }
        return true
    }

    private fun decryptInWindow(keyId: String, blinded: ByteArray): FriendAnswer = try {
        FriendAnswer.Done(decryptCipher(keyId).doFinal(blinded))
    } catch (e: UserNotAuthenticatedException) {
        FriendAnswer.Failed("the unlock ran out before the answer: try again")
    } catch (e: KeyPermanentlyInvalidatedException) {
        FriendAnswer.Failed("this friend key is gone: the owner must choose a new friend")
    } catch (e: Exception) {
        FriendAnswer.Failed("could not decrypt: ${e.javaClass.simpleName}")
    }

    private class PendingWindow(
        val keyId: String,
        val blinded: ByteArray,
        val onAnswer: (FriendAnswer) -> Unit,
    )

    private const val WINDOW_REQUEST = 0x6672

    private var pending: PendingWindow? = null

    /** The attestation chain of the key for [keyId], leaf first, DER. Empty if there is no key. */
    fun attestationChain(keyId: String): List<ByteArray> =
        keyStore().getCertificateChain(alias(keyId))?.map { it.encoded }.orEmpty()

    private const val OWNER_HMAC_ALIAS = "firl.owner.hmac"

    /**
     * The owner's HMAC key, made once per phone (ADR 0069): HMAC-SHA-256 in the TEE,
     * per-use unlock like the friend key (the 9/10 window isn't used here).
     */
    fun createOwnerHmac(strongBiometric: Boolean) {
        if (keyStore().containsAlias(OWNER_HMAC_ALIAS)) return
        val builder = KeyGenParameterSpec.Builder(OWNER_HMAC_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setIsStrongBoxBacked(false)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(false)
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
     * HMAC-SHA-256 of [input] under the owner's key, after one unlock per use.
     * Answers like [decrypt]; the 9/10 window isn't built for this key yet.
     */
    fun hmac(
        activity: Activity,
        input: ByteArray,
        strongBiometric: Boolean,
        onAnswer: (FriendAnswer) -> Unit,
    ) {
        val keyguard = activity.getSystemService(KeyguardManager::class.java)
        if (keyguard?.isDeviceSecure != true) {
            onAnswer(FriendAnswer.NoScreenLock)
            return
        }
        if (windowSeconds(strongBiometric) > 0) {
            onAnswer(FriendAnswer.Failed("the owner's key on Android 9 and 10 without a strong biometric isn't built yet"))
            return
        }
        val mac = try {
            val key = keyStore().getKey(OWNER_HMAC_ALIAS, null) as? SecretKey
                ?: throw IllegalStateException("no owner key")
            Mac.getInstance("HmacSHA256").apply { init(key) }
        } catch (e: KeyPermanentlyInvalidatedException) {
            onAnswer(FriendAnswer.Failed("the owner's key is gone: the words must be set up again"))
            return
        } catch (e: Exception) {
            onAnswer(FriendAnswer.Failed("no owner key on this phone"))
            return
        }
        val executor = activity.mainExecutor
        var answered = false
        fun answer(a: FriendAnswer) {
            if (answered) return
            answered = true
            onAnswer(a)
        }
        val builder = BiometricPrompt.Builder(activity)
            .setTitle("Set up or resume words recovery")
            .setDescription("Confirm to use the phone's key")
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL,
            )
        } else {
            builder.setNegativeButton("Cancel", executor) { _, _ -> answer(FriendAnswer.Cancelled) }
        }
        builder.build().authenticate(
            BiometricPrompt.CryptoObject(mac),
            CancellationSignal(),
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    val used = result.cryptoObject?.mac
                    if (used == null) {
                        answer(FriendAnswer.Failed("the unlock gave no key"))
                        return
                    }
                    answer(FriendAnswer.Done(used.doFinal(input)))
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                    answer(
                        when (errorCode) {
                            BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
                            BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> FriendAnswer.Cancelled
                            BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT -> FriendAnswer.TimedOut
                            else -> FriendAnswer.Failed("the unlock failed (code $errorCode)")
                        },
                    )
                }
            },
        )
    }

    /** Deletes the key for [keyId] (the core's DeleteRsa, when a setup is erased). */
    fun delete(keyId: String) {
        keyStore().deleteEntry(alias(keyId))
    }

    /** The unlock window for this phone, in seconds; -1 means one unlock per use. */
    fun windowSeconds(strongBiometric: Boolean): Int =
        if (Build.VERSION.SDK_INT < 30 && !strongBiometric) FALLBACK_WINDOW_SECONDS else -1

    /** Whether the phone can use a strong biometric now (Android 11 and up; false before, where it isn't asked). */
    fun hasStrongBiometric(context: android.content.Context): Boolean {
        if (Build.VERSION.SDK_INT < 30) return false
        val manager = context.getSystemService(BiometricManager::class.java)
        return manager.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) ==
            BiometricManager.BIOMETRIC_SUCCESS
    }

    private fun spec(name: String, attestationChallenge: ByteArray, strongBiometric: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(name, KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(2048)
            .setAlgorithmParameterSpec(RSAKeyGenParameterSpec(2048, RSAKeyGenParameterSpec.F4))
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setIsStrongBoxBacked(false)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(false)
            .setAttestationChallenge(attestationChallenge)
        val window = windowSeconds(strongBiometric)
        if (window > 0) {
            builder.setUserAuthenticationValidityDurationSeconds(window)
        } else if (Build.VERSION.SDK_INT >= 30) {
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
