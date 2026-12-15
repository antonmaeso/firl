package dev.firl.app

import android.content.Context
import dev.firl.platform.DeviceSigner
import dev.firl.platform.SignerException
import dev.firl.platform.android.KeyPolicy
import dev.firl.platform.android.KeystoreDbKey
import dev.firl.platform.android.KeystoreSigner
import dev.firl.platform.android.UnlockState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.firl_ffi.FirlNode
import uniffi.firl_ffi.HardwareKey
import uniffi.firl_ffi.KeyException

/** The identity key as the core asks for it (ADR 0060): DER signatures, errors as [KeyException]. */
class SignerKey(private val signer: DeviceSigner) : HardwareKey {
    override fun publicKey(): ByteArray = signer.publicKey

    override fun attestationChain(): List<ByteArray> = signer.attestationChain

    override fun sign(message: ByteArray): ByteArray = try {
        signer.sign(message)
    } catch (e: SignerException) {
        throw when (e.reason) {
            SignerException.Reason.NEEDS_AUTH -> KeyException.NeedsAuth()
            SignerException.Reason.CANCELLED -> KeyException.Cancelled()
            SignerException.Reason.KEY_INVALIDATED -> KeyException.KeyInvalidated()
            SignerException.Reason.UNAVAILABLE -> KeyException.Unavailable()
        }
    }
}

/**
 * Opens the phone in [folder] with its keys in the Android Keystore (ADR
 * 0060): the identity key ([KeystoreSigner]) and the storage key
 * ([KeystoreDbKey]), both made on first use as [policy] asks. Throws
 * [dev.firl.platform.UnsupportedPhoneException] if the phone can't keep
 * them so, and `FirlException.CannotStart` if the core refuses the key.
 */
suspend fun openHardwarePhone(
    context: Context,
    folder: String,
    policy: KeyPolicy,
    unlock: UnlockState,
    relayUrl: String?,
): FirlNode {
    val (signer, storage) = withContext(Dispatchers.IO) {
        KeystoreSigner.open(context, policy, unlock) to KeystoreDbKey(context, policy).storageKey()
    }
    try {
        return FirlNode.open(folder, SignerKey(signer), storage, relayUrl, false)
    } finally {
        storage.fill(0)
    }
}
