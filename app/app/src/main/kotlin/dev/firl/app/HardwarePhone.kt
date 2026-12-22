package dev.firl.app

import android.content.Context
import dev.firl.domain.FirlProblem
import dev.firl.platform.DeviceSigner
import dev.firl.platform.SignerException
import dev.firl.platform.UnsupportedPhoneException
import dev.firl.platform.android.KeyPolicy
import dev.firl.platform.android.KeystoreDbKey
import dev.firl.platform.android.KeystoreSigner
import dev.firl.platform.android.UnlockState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import java.security.GeneralSecurityException
import kotlinx.coroutines.withContext
import uniffi.firl_ffi.FirlException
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
        // Opening signs with the identity key; after the unlock window that
        // needs the person's fingerprint or screen lock first.
        val node = withUnlock(unlock) { FirlNode.open(folder, SignerKey(signer), storage, relayUrl, false) }
        // The friend key needs no activity at open: its prompts queue on FriendPrompts (ADR 0069).
        node.attachFriendKey(AndroidFriendKey(context) { node.finishKeyOp(it) })
        // Starts the key making for any enrolment already waiting (ADR 0069). It needs no unlock:
        // the key is made without a prompt, and its attestation goes to the owner's phone.
        node.startFriendKeyMakes()
        return node
    } finally {
        storage.fill(0)
    }
}

/** What set-up shows when the person didn't unlock in time, or dismissed the prompt. */
internal const val UNLOCK_FIRST = "unlock the phone, then tap Try again"

/**
 * Runs [open]; if it failed because a signature needed an unlock
 * ([UnlockState.asks] grew), waits up to [waitMillis] for the person's answer
 * and runs it again once they unlocked, at most [attempts] times in all.
 * If they dismissed the prompt or didn't answer, throws [stillLocked] (by
 * default a [FirlProblem] of kind `CANNOT_START` saying to unlock first).
 * Other failures pass through.
 * Opening is the person's own step (or a rare background one), so a recent
 * dismissal doesn't keep the prompt away.
 */
internal suspend fun <T> withUnlock(
    unlock: UnlockState,
    attempts: Int = 3,
    waitMillis: Long = 120_000,
    stillLocked: () -> Exception = { FirlProblem(FirlProblem.Kind.CANNOT_START, UNLOCK_FIRST) },
    open: suspend () -> T,
): T {
    require(attempts >= 1)
    unlock.personAsked()
    repeat(attempts - 1) {
        val asks = unlock.asks
        val unlocks = unlock.unlocks
        try {
            return open()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (unlock.asks == asks) throw e
            if (!unlock.answer(unlocks, waitMillis)) throw stillLocked()
        }
    }
    return open()
}

/**
 * Runs [open], turning each way opening a phone fails (the core refuses, the
 * phone can't keep the keys as asked, the keystore fails) into a
 * [FirlProblem] of kind `CANNOT_START`, which the set-up screen shows.
 */
internal inline fun <T> cannotStart(open: () -> T): T = try {
    open()
} catch (e: FirlException) {
    throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
} catch (e: UnsupportedPhoneException) {
    throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
} catch (e: GeneralSecurityException) {
    // The keystore failed, or the wrapped storage key didn't open.
    throw FirlProblem(FirlProblem.Kind.CANNOT_START, "the phone's keystore: ${e.javaClass.simpleName}")
} catch (e: IllegalStateException) {
    throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
}
