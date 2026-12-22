package dev.firl.domain

import kotlinx.coroutines.flow.Flow

/**
 * Recovery with words and friends (ADR 0069): what the screens see and do. The
 * app's adapter maps the core's FFI onto this; screens never see generated bindings.
 *
 * The words are a secret: they are never logged, and never shown outside the words
 * screens. Every command throws [FirlProblem] when it fails.
 */
interface WordsRecovery {
    /** Emits when something changed here (a friend answered, a request came in); re-read the queries then. */
    val changes: Flow<Unit>

    /** Where the recovery is on this phone. In memory; survives closing the app. */
    fun progress(): WordsProgress

    /** Chooses how many friends and words (Settings). Only before a setup begins. */
    fun setShape(shape: WordsShape)

    /** Makes new words and returns them once. Until a friend is enrolled, calling again replaces them. */
    suspend fun beginSetup(): List<String>

    /** Enrols one friend, at a meeting, with the words typed in (one friend at a time). */
    suspend fun enrolFriend(contactId: String, words: List<String>)

    /** Ends enrolment with the friends enrolled so far (needs at least [WordsProgress.friendsNeeded]). */
    suspend fun finishEnrolment()

    /** Requests waiting for this phone's unlock (friend side). */
    fun shareRequests(): List<ShareRequest>

    /** The person asked for help: the phone starts its unlock. Returns at once; see [WordsRecovery.progress]. */
    fun answerShareRequest(id: String)

    /** Drops a request without answering. */
    fun declineShareRequest(id: String)

    /** Recovers this account on a new phone with the words, once the friends have answered. */
    suspend fun recoverWithWords(words: List<String>)

    /** Checks typed words one by one; pure. */
    fun checkWords(words: List<String>, wanted: Int): WordsEntry
}

/** The shape of the owner's recovery: how many friends hold a share (N) and how many words (W). */
data class WordsShape(val friendsChosen: Int, val wordCount: Int) {
    companion object {
        /** The default: five friends, six words (ADR 0069). */
        val DEFAULT = WordsShape(friendsChosen = 5, wordCount = 6)
    }
}

/** Where the words-and-friends recovery is. */
enum class WordsPhase {
    /** No setup, or the last one was erased. No recovery. */
    NOT_SET_UP,

    /** Friends are being added, one at a time. Recovery isn't possible yet. */
    ENROLLING,

    /** Enough friends are enrolled: recovery works. */
    READY,
}

/** Progress of the recovery on this phone. */
data class WordsProgress(
    val phase: WordsPhase,
    val shape: WordsShape,
    val friendsEnrolled: Int,
    /** Friends needed to recover (K, ADR 0050: 3 for N = 3 to 5). */
    val friendsNeeded: Int,
    /** Unix seconds when enrolment ends on its own (the 30-day backstop, proposed), or null. */
    val enrolmentEndsAt: Long?,
) {
    /** "No recovery yet" until enough friends are enrolled (ADR 0069). */
    val recoveryPossible: Boolean get() = phase == WordsPhase.READY

    /** Friends still to add before recovery works. */
    val friendsStillNeeded: Int get() = (friendsNeeded - friendsEnrolled).coerceAtLeast(0)

    /** Enrolment can end now, with the friends enrolled so far. */
    val canFinish: Boolean get() = phase == WordsPhase.ENROLLING && friendsEnrolled >= friendsNeeded

    companion object {
        val NOT_SET_UP = WordsProgress(WordsPhase.NOT_SET_UP, WordsShape.DEFAULT, 0, 3, null)
    }
}

/** A request waiting for this phone's unlock, from a friend's point of view. */
data class ShareRequest(
    val id: String,
    /** The name this phone shows for the person asking. */
    val askerName: String,
    val kind: ShareKind,
)

enum class ShareKind {
    /** The owner is adding this phone as a friend. */
    ENROL,

    /** Someone is recovering the account with the words. */
    RECOVER,
}

/** How far the typed words are. */
data class WordsEntry(val wanted: Int, val unknown: List<Int>, val complete: Boolean)
