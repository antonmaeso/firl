package dev.firl.domain

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNodeInterface
import uniffi.firl_ffi.SavedRecoveryProblem
import uniffi.firl_ffi.SetupWordsFit
import uniffi.firl_ffi.RecoveryAnswer as CoreAnswer
import uniffi.firl_ffi.ShareKind as CoreShareKind
import uniffi.firl_ffi.ShareRequest as CoreShareRequest
import uniffi.firl_ffi.WordsRecoveryState as CoreRecoveryState
import uniffi.firl_ffi.WordsShape as CoreShape
import uniffi.firl_ffi.WordsState as CoreState
import uniffi.firl_ffi.WordsStatus as CoreStatus
import uniffi.firl_ffi.checkSecretWords

/**
 * [WordsRecovery] over the real core (ADR 0069). Built against the release
 * library, so the dev build and the release build run the same recovery.
 *
 * Each call is one FFI command. Words go in and out only as the arguments the
 * core names; nothing here logs them, and exception text never carries them.
 *
 * Contact cards are not in the core's FFI yet: [contactCards] is empty.
 *
 * [clock] gives Unix seconds for the meeting dates, which the core does not
 * return yet (see [meetings]).
 */
class FirlWordsRecovery(
    private val node: FirlNodeInterface,
    private val clock: () -> Long = { System.currentTimeMillis() / 1000 },
    /** The platform's answer for this phone (Android 11 or later). Supplied by the app. */
    private val keepsPieces: () -> Boolean = { true },
    /** Whether this phone can keep the owner's recovery key. Supplied by the app. */
    private val ownerFits: () -> Boolean = { true },
) : WordsRecovery {
    private val changed = MutableSharedFlow<Unit>(extraBufferCapacity = 8)

    override val changes: Flow<Unit> = changed.asSharedFlow()

    override fun progress(): WordsProgress = node.wordsStatus().toDomain()

    override fun setShape(shape: WordsShape) {
        translate {
            node.setWordsShape(CoreShape(shape.friendsChosen.toUInt(), shape.wordCount.toUInt()))
        }
        changedNow()
    }

    override suspend fun beginSetup(): List<String> = translate { node.beginWordsSetup() }.also { changedNow() }

    override fun keepEarlierSetup() {
        recovery(RecoveryProblem.CANNOT_RECOVER) { node.cancelWordsSetup() }
        changedNow()
    }

    override suspend fun enrolFriend(contactId: String, words: List<String>) {
        try {
            node.enrolFriend(contactId, words)
        } catch (e: FirlException.RecoveryFailed) {
            // The core's attestation refusal names the old phone; any other refusal here is the words.
            val kind = if (e.reason.contains("too old")) RecoveryProblem.FRIEND_TOO_OLD else RecoveryProblem.WRONG_WORDS
            throw WordsRecoveryProblem(kind)
        } catch (e: FirlException) {
            throw e.toProblem()
        }
        changedNow()
    }

    override suspend fun finishEnrolment() {
        recovery(RecoveryProblem.CANNOT_RECOVER) { node.finishEnrolment() }
        changedNow()
    }

    override fun shareRequests(): List<ShareRequest> = node.shareRequests().map { it.toDomain() }

    override fun answerShareRequest(id: String) {
        translate { node.answerShareRequest(id) }
    }

    override fun declineShareRequest(id: String) {
        translate { node.declineShareRequest(id) }
        changedNow()
    }

    /** `needed` stays 0 until the first friend's phone has said it, so the state decides. */
    override fun inRecoveryMode(): Boolean = when (node.wordsRecoveryStatus().state) {
        CoreRecoveryState.COLLECTING, CoreRecoveryState.READY, CoreRecoveryState.FINISHED -> true
        else -> false
    }

    /** The screens enter recovery mode by the words (see [enterRecoveryWords]); nothing is held before that. */
    override fun startRecoveryMode() = Unit

    override fun meetings(): RecoveryMeetings {
        val status = node.wordsRecoveryStatus()
        val needed = status.needed.toInt()
        val found = status.found.toInt()
        // The core keeps counts, not dates, so a met friend shows the day of this
        // read; the first `found` slots are the friends answered so far.
        return RecoveryMeetings(needed, List(needed) { i -> if (i < found) clock() else null })
    }

    override suspend fun enterRecoveryWords(words: List<String>) {
        // Not "wrong words": nobody knows that yet. The refusal says why (this phone is already in use).
        translate { node.startWordsRecovery(words) }
        changedNow()
    }

    /**
     * Holds the meeting, then asks the friend met in person for its share until
     * the friend's person has unlocked. A failure leaves the meeting open, so
     * the person can try again; the core drops it after five minutes.
     */
    override suspend fun meetFriend() {
        holdWithPatience()
        val end = clock() + ASK_FOR_SECS
        while (!askInMeeting()) {
            if (clock() >= end) throw WordsRecoveryProblem(RecoveryProblem.FRIEND_DID_NOT_ANSWER)
            delay(ASK_EVERY_MS)
        }
        node.wordsMeetingEnd()
        if (node.wordsRecoveryStatus().state == CoreRecoveryState.READY) {
            finishRecovery()
        } else {
            // Keep the answers sealed under the chip so a restart doesn't lose them.
            translate { node.saveWordsRecovery() }
        }
        changedNow()
    }

    /**
     * The friend's phone may finish its side of the meeting a moment after this one, and refuses
     * until then; a friend who hasn't picked who they help gets a few seconds to do it.
     */
    private suspend fun holdWithPatience() {
        repeat(HOLD_TRIES - 1) {
            try {
                return holdInMeeting()
            } catch (e: WordsRecoveryProblem) {
                delay(ASK_EVERY_MS)
            }
        }
        holdInMeeting()
    }

    override suspend fun resumeRecovery(): Boolean {
        try {
            node.resumeWordsRecovery()
        } catch (e: FirlException.RecoveryFailed) {
            return false
        } catch (e: FirlException) {
            throw e.toProblem()
        }
        // The chip answers once the person has unlocked.
        val end = clock() + UNLOCK_FOR_SECS
        while (!inRecoveryMode()) {
            when (node.wordsRecoveryStatus().savedProblem) {
                SavedRecoveryProblem.OLDER_VERSION -> throw WordsRecoveryProblem(RecoveryProblem.SAVED_IN_OLDER_VERSION)
                SavedRecoveryProblem.DAMAGED -> throw WordsRecoveryProblem(RecoveryProblem.SAVED_IS_DAMAGED)
                null -> Unit
            }
            if (clock() >= end) throw FirlProblem(FirlProblem.Kind.UNLOCK_NEEDED, "")
            delay(ASK_EVERY_MS / 2)
        }
        changedNow()
        return true
    }

    override suspend fun finishRecovery() {
        recovery(RecoveryProblem.WRONG_WORDS) { node.finishWordsRecovery() }
        changedNow()
    }

    override fun cancelRecovery() {
        node.cancelWordsRecovery()
        changedNow()
    }

    override fun waitEndsAt(): Long? = node.wordsRecoveryStatus()
        .takeIf { it.state == CoreRecoveryState.FINISHED }?.waitEndsAt?.toLong()

    override fun openHelpFor(ownerId: String) = translate { node.openHelpFor(ownerId) }

    override fun closeHelp() = node.closeHelp()

    override fun ownerPhoneFits(): Boolean = ownerFits()

    override suspend fun holdInMeeting() {
        recovery(RecoveryProblem.FRIEND_CANNOT_HELP) { node.recoveryHoldInMeeting() }
        changedNow()
    }

    override suspend fun askInMeeting(): Boolean {
        val answer = recovery(RecoveryProblem.FRIEND_CANNOT_HELP) { node.recoveryAskInMeeting() }
        changedNow()
        return answer is CoreAnswer.Found
    }

    override fun moveCancelled(): Boolean = node.wordsRecoveryStatus().state == CoreRecoveryState.CANCELLED

    /** The old phone's view: the core's pending move (a words move too). The fingerprint is the start of the new key. */
    override fun pendingMove(): PendingMove? = node.pendingMove()?.let {
        PendingMove(takesEffectAt = it.takesEffectAt.toLong(), newKeyFingerprint = it.newPhone.id.take(12))
    }

    /** "Stop this": signs the cancel and posts it to the groups. Zero groups still counts as cancelled. */
    override suspend fun cancelMove() {
        recovery(RecoveryProblem.CANNOT_RECOVER) { node.cancelMove() }
    }

    override suspend fun keepPendingMove() {
        recovery(RecoveryProblem.CANNOT_RECOVER) { node.keepMove() }
    }

    /** Contact cards are not in the core's FFI yet (see the class note). */
    override fun contactCards(): List<ContactCard> = emptyList()

    override fun acceptContactCard(id: String) {
        notBuilt("accepting a contact card")
    }

    override fun friendCanKeepPiece(): Boolean = keepsPieces()

    /** The core's check against this phone's setup, with the owner's unlock. Leaves nothing behind. */
    override suspend fun wordsFitSetup(words: List<String>): SetupWordsCheck =
        recovery(RecoveryProblem.CANNOT_RECOVER) {
            when (node.checkSetupWords(words)) {
                SetupWordsFit.FITS -> SetupWordsCheck.FITS
                SetupWordsFit.DOES_NOT_FIT -> SetupWordsCheck.NOT_THESE_WORDS
                SetupWordsFit.UNLOCK_NEEDED -> SetupWordsCheck.UNLOCK_NEEDED
            }
        }

    override fun checkWords(words: List<String>, wanted: Int): WordsEntry {
        val check = checkSecretWords(words, wanted.toUInt())
        return WordsEntry(
            wanted = check.wanted.toInt(),
            unknown = check.unknown.map { it.toInt() },
            complete = check.complete,
        )
    }

    private fun changedNow() {
        changed.tryEmit(Unit)
    }

    private fun notBuilt(what: String): Nothing =
        throw FirlProblem(FirlProblem.Kind.FAILED, "$what is not built yet (ADR 0069)")

    private companion object {
        /** Under the core's five minutes for one meeting, so the person hears "ask again" first. */
        const val ASK_FOR_SECS = 4 * 60L
        const val UNLOCK_FOR_SECS = 60L
        const val ASK_EVERY_MS = 1_000L
        const val HOLD_TRIES = 6
    }
}

/**
 * Runs one recovery call. A core refusal of the recovery itself becomes a
 * [WordsRecoveryProblem] with [onRefused] for the screen; anything else goes
 * through the usual [FirlProblem] mapping.
 */
private inline fun <T> recovery(onRefused: RecoveryProblem, f: () -> T): T = try {
    f()
} catch (e: FirlException.RecoveryFailed) {
    throw WordsRecoveryProblem(onRefused)
} catch (e: FirlException) {
    throw e.toProblem()
}

private fun CoreStatus.toDomain() = WordsProgress(
    phase = when (state) {
        CoreState.NOT_SET_UP -> WordsPhase.NOT_SET_UP
        CoreState.ENROLLING -> WordsPhase.ENROLLING
        CoreState.READY -> WordsPhase.READY
    },
    shape = WordsShape(friendsChosen = shape.friendsChosen.toInt(), wordCount = shape.wordCount.toInt()),
    friendsEnrolled = friendsEnrolled.toInt(),
    friendsNeeded = friendsNeeded.toInt(),
    enrolmentEndsAt = enrolmentEndsAt?.toLong(),
    contactsWaiting = contactsWithoutCert.toInt(),
    replacing = replacing,
)

private fun CoreShareRequest.toDomain() = ShareRequest(
    id = id,
    askerName = askerName,
    kind = when (kind) {
        CoreShareKind.ENROL -> ShareKind.ENROL
        CoreShareKind.RECOVER -> ShareKind.RECOVER
    },
)
