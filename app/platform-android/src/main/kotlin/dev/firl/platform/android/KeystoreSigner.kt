package dev.firl.platform.android

import android.app.KeyguardManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.UserNotAuthenticatedException
import dev.firl.platform.DeviceSigner
import dev.firl.platform.KeyProtectionLevel
import dev.firl.platform.SignerException
import dev.firl.platform.UnsupportedPhoneException
import java.security.GeneralSecurityException
import java.security.Key
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.ProviderException
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory

/** The Android keystore's provider name. */
internal const val ANDROID_KEYSTORE = "AndroidKeyStore"

/** Is a screen lock set (PIN, pattern, password; biometrics need one)? */
fun hasScreenLock(context: Context): Boolean =
    context.getSystemService(KeyguardManager::class.java)?.isDeviceSecure == true

/** Does this phone have a StrongBox chip? */
internal fun hasStrongBox(context: Context): Boolean =
    context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

/** Where the keystore keeps [key], as it reports it. */
internal fun levelOf(key: Key): KeyProtectionLevel {
    val info = when (key) {
        is PrivateKey -> KeyFactory.getInstance(key.algorithm, ANDROID_KEYSTORE).getKeySpec(key, KeyInfo::class.java)
        is SecretKey -> SecretKeyFactory.getInstance(key.algorithm, ANDROID_KEYSTORE).getKeySpec(key, KeyInfo::class.java) as KeyInfo
        else -> return KeyProtectionLevel.SOFTWARE
    }
    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        when (info.securityLevel) {
            KeyProperties.SECURITY_LEVEL_STRONGBOX -> KeyProtectionLevel.STRONGBOX
            KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT,
            KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE,
            -> KeyProtectionLevel.TRUSTED_ENVIRONMENT
            else -> KeyProtectionLevel.SOFTWARE
        }
    } else {
        @Suppress("DEPRECATION")
        if (info.isInsideSecureHardware) KeyProtectionLevel.TRUSTED_ENVIRONMENT else KeyProtectionLevel.SOFTWARE
    }
}

/**
 * The identity key in the Android Keystore (ADR 0002, ADR 0060): P-256,
 * made in StrongBox if the phone has one, else in the TEE, with a key
 * attestation; it signs only for [KeyPolicy.unlockWindowSeconds] after the
 * person unlocks (screen lock or BiometricPrompt). A key the keystore keeps
 * in software is refused unless [KeyPolicy.allowSoftware] (dev builds).
 *
 * Nothing here logs; the private key never leaves the keystore.
 */
class KeystoreSigner private constructor(
    override val protection: KeyProtectionLevel,
    private val unlock: UnlockState,
) : DeviceSigner {
    private val store: KeyStore get() = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }

    override val publicKey: ByteArray
        get() {
            val key = store.getCertificate(ALIAS).publicKey as ECPublicKey
            return sec1Uncompressed(key.w.affineX, key.w.affineY)
        }

    override val attestationChain: List<ByteArray>
        get() = store.getCertificateChain(ALIAS)?.map { it.encoded }.orEmpty()

    override fun sign(message: ByteArray): ByteArray = try {
        val key = store.getKey(ALIAS, null) as PrivateKey
        Signature.getInstance("SHA256withECDSA").run {
            initSign(key)
            update(message)
            sign()
        }
    } catch (e: UserNotAuthenticatedException) {
        unlock.ask()
        throw SignerException(SignerException.Reason.NEEDS_AUTH, e)
    } catch (e: KeyPermanentlyInvalidatedException) {
        throw SignerException(SignerException.Reason.KEY_INVALIDATED, e)
    } catch (e: GeneralSecurityException) {
        throw SignerException(SignerException.Reason.UNAVAILABLE, e)
    } catch (e: ProviderException) {
        throw SignerException(SignerException.Reason.UNAVAILABLE, e)
    }

    companion object {
        /** The identity key's name in the keystore. */
        const val ALIAS = "firl.identity.1"

        /**
         * The identity key, made on first use. Throws
         * [UnsupportedPhoneException] if this phone can't keep it as [policy]
         * asks (no secure hardware, no screen lock).
         */
        fun open(context: Context, policy: KeyPolicy, unlock: UnlockState): KeystoreSigner {
            val store = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
            if (!store.containsAlias(ALIAS)) {
                policy.checkScreenLock(hasScreenLock(context))
                make(context, policy)
            }
            val level = levelOf(store.getKey(ALIAS, null))
            try {
                policy.check(level)
            } catch (e: UnsupportedPhoneException) {
                store.deleteEntry(ALIAS)
                throw e
            }
            return KeystoreSigner(level, unlock)
        }

        private fun spec(policy: KeyPolicy, strongBox: Boolean, attest: Boolean): KeyGenParameterSpec =
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .apply {
                    if (attest) setAttestationChallenge(ATTESTATION_CHALLENGE)
                    if (strongBox) setIsStrongBoxBacked(true)
                    if (policy.requireUserAuth) {
                        setUserAuthenticationRequired(true)
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                            setUserAuthenticationParameters(
                                policy.unlockWindowSeconds,
                                KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
                            )
                        } else {
                            @Suppress("DEPRECATION")
                            setUserAuthenticationValidityDurationSeconds(policy.unlockWindowSeconds)
                        }
                    }
                }
                .build()

        /** StrongBox first, then the TEE; without attestation only where software keys are allowed. */
        private fun make(context: Context, policy: KeyPolicy) {
            val tries = buildList {
                if (hasStrongBox(context)) add(spec(policy, strongBox = true, attest = true))
                add(spec(policy, strongBox = false, attest = true))
                if (policy.allowSoftware) add(spec(policy, strongBox = false, attest = false))
            }
            var last: Exception? = null
            for (s in tries) {
                try {
                    KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, ANDROID_KEYSTORE).run {
                        initialize(s)
                        generateKeyPair()
                    }
                    return
                } catch (e: ProviderException) {
                    last = e // StrongBoxUnavailableException is one
                } catch (e: GeneralSecurityException) {
                    last = e
                }
            }
            throw UnsupportedPhoneException("This phone couldn't make a hardware key: ${last?.javaClass?.simpleName}")
        }
    }
}
