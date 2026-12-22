package dev.firl.platform.android

import android.hardware.biometrics.BiometricManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyPairGenerator
import java.security.spec.RSAKeyGenParameterSpec
import java.security.KeyStore
import java.security.PrivateKey
import javax.crypto.Cipher

/**
 * A friend's RSA key for recovery (ADR 0069), one per owner being helped.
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

    /** Name of the key for [ownerId] in the Keystore. */
    fun alias(ownerId: String): String = PREFIX + ownerId

    /** Whether a key for [ownerId] exists in the Keystore. */
    fun exists(ownerId: String): Boolean = keyStore().containsAlias(alias(ownerId))

    /**
     * Makes the key for [ownerId] if it doesn't exist, with [attestationChallenge]
     * from the core, and returns its public key (DER, X.509). [strongBiometric]
     * says whether the phone has a strong biometric enrolled (Android 11 and up
     * always allow the phone's PIN; Android 9 and 10 don't, so the window is used there).
     */
    fun create(ownerId: String, attestationChallenge: ByteArray, strongBiometric: Boolean): ByteArray {
        val name = alias(ownerId)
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
    fun decryptCipher(ownerId: String): Cipher {
        val key = keyStore().getKey(alias(ownerId), null) as? PrivateKey
            ?: throw IllegalStateException("no friend key for this owner")
        return Cipher.getInstance("RSA/ECB/NoPadding").apply { init(Cipher.DECRYPT_MODE, key) }
    }

    /** Deletes the key for [ownerId] (the owner removed the recovery). */
    fun delete(ownerId: String) {
        keyStore().deleteEntry(alias(ownerId))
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
