package dev.firl.platform

/**
 * The phone's identity key in secure hardware (ADR 0002, ADR 0060): a P-256
 * key made inside StrongBox or the TEE that never leaves it. The core asks
 * for signatures through it; nothing else reaches the key.
 */
interface DeviceSigner {
    /** The public key, SEC1 uncompressed (65 bytes). */
    val publicKey: ByteArray

    /** The key's attestation certificate chain, leaf first, DER each. */
    val attestationChain: List<ByteArray>

    /** Where the key lives, as the phone reports it. */
    val protection: KeyProtectionLevel

    /**
     * Signs [message]: ECDSA over SHA-256, DER encoded. Never waits for the
     * person: if they must unlock first, throws [SignerException] with
     * [SignerException.Reason.NEEDS_AUTH] and [KeyUnlock.needed] turns true.
     */
    fun sign(message: ByteArray): ByteArray
}

/** Where a hardware key lives, as the phone's keystore reports it. */
enum class KeyProtectionLevel {
    /** A separate security chip. */
    STRONGBOX,

    /** The Trusted Execution Environment. */
    TRUSTED_ENVIRONMENT,

    /** Ordinary memory: refused outside dev builds. */
    SOFTWARE,
}

/** Why a [DeviceSigner] didn't sign. */
class SignerException(val reason: Reason, cause: Throwable? = null) : Exception(reason.name, cause) {
    /** What went wrong. */
    enum class Reason {
        /** The person must unlock (fingerprint, face or screen lock) first. */
        NEEDS_AUTH,

        /** The person dismissed the prompt. */
        CANCELLED,

        /** The key no longer works (e.g. the screen lock was removed); recover the identity. */
        KEY_INVALIDATED,

        /** The keystore failed for another reason. */
        UNAVAILABLE,
    }
}

/** This phone can't keep keys the way this build requires (release: no secure hardware, no screen lock). */
class UnsupportedPhoneException(message: String) : Exception(message)
