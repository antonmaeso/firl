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

    /**
     * Goes back to the earlier setup while a new one replaces it ([WordsProgress.replacing]): the new words
     * and the friends added to them stop counting.
     */
    fun keepEarlierSetup()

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

    /** Whether this phone is in recovery mode: first run or after a reset, until the recovery is finished. */
    fun inRecoveryMode(): Boolean

    /** The person chose "Recover my account" on the first screen. */
    fun startRecoveryMode()

    /**
     * The friends met so far on this new phone, kept on this phone (friends can be met
     * on different days). Friends are shown by number only, never by name.
     */
    fun meetings(): RecoveryMeetings

    /**
     * The person typed the six words once, on the new phone. The phone keeps them for the
     * recovery (encrypted, behind an unlock) so friends can be met on different days.
     * Throws [WordsRecoveryProblem] if they can't be used.
     */
    suspend fun enterRecoveryWords(words: List<String>)

    /**
     * Records one friend's answer, at a meeting, with the words entered once. Throws
     * [WordsRecoveryProblem] when the answer can't be used (see [RecoveryProblem]).
     * Runs [holdInMeeting], then [askInMeeting] again and again until the friend has unlocked
     * their phone, then ends the meeting; with the last friend it goes on to [finishRecovery].
     * After a failure it can be called again within the meeting's five minutes.
     */
    suspend fun meetFriend()

    /**
     * Opens a recovery saved on this phone before the app was closed, with the owner's unlock: the
     * words aren't typed again. False if nothing is saved. Throws [WordsRecoveryProblem]
     * ([RecoveryProblem.needsStartAgain]) when it can't go on; it stays saved until [cancelRecovery].
     */
    suspend fun resumeRecovery(): Boolean

    /** Enough friends answered: rebuilds the account's key and starts the 48 hours. */
    suspend fun finishRecovery()

    /** Erases the words and the answers so far on this new phone. */
    fun cancelRecovery()

    /** On the new phone: Unix seconds when the 48 hours end, or null when no wait is running. */
    fun waitEndsAt(): Long?

    /**
     * Friend side: the person picked whose recovery they help with. A new phone gets an answer only
     * for that contact, and only for ten minutes.
     */
    fun openHelpFor(ownerId: String)

    /** Friend side: done helping; nothing more is answered. */
    fun closeHelp()

    /**
     * Whether this phone can keep the owner's own recovery key: Android 11, or on Android 9 and 10 a
     * fingerprint the phone's secure chip accepts for each use (ADR 0069).
     */
    fun ownerPhoneFits(): Boolean

    /**
     * The hold step of a friend's meeting: runs straight after the meeting is confirmed, while it
     * is still open (the core's window is five minutes). Throws [WordsRecoveryProblem] as above.
     */
    suspend fun holdInMeeting()

    /** The ask step of a friend's meeting. False while the friend hasn't unlocked yet: ask again. */
    suspend fun askInMeeting(): Boolean

    /** The move to this account, waiting out its 48 hours, if one is pending (new phone or old phone). */
    fun pendingMove(): PendingMove?

    /** The old phone cancelled the move: this recovery has stopped (the core's Cancelled state). */
    fun moveCancelled(): Boolean

    /** The old phone's owner says the move is theirs: the warning goes away. */
    suspend fun keepPendingMove()

    /** The old phone cancels the pending move. Needs the phone's unlock; the adapter asks for it. */
    suspend fun cancelMove()

    /** Recovery cards from contacts, waiting for a check. */
    fun contactCards(): List<ContactCard>

    /** The person checked the card and chose to wait the 48 hours. */
    fun acceptContactCard(id: String)

    /**
     * Whether this phone can keep a recovery piece for a friend: Android 11 or later (ADR 0069). A friend
     * whose phone can't is refused before the answer, so the request screen can say so.
     */
    fun friendCanKeepPiece(): Boolean

    /** Checks typed words one by one; pure. */
    fun checkWords(words: List<String>, wanted: Int): WordsEntry

    /**
     * Whether typed words are the words of this setup, checked on this phone before anything is
     * sent to a friend. Needs the owner's unlock ([SetupWordsCheck.UNLOCK_NEEDED] when it isn't given).
     */
    suspend fun wordsFitSetup(words: List<String>): SetupWordsCheck
}

/** The answer to [WordsRecovery.wordsFitSetup]. */
enum class SetupWordsCheck {
    FITS,
    /** Not the words of this setup (wrong count, wrong words, or a word not in the list). */
    NOT_THESE_WORDS,
    /** The owner's key wasn't unlocked in time: ask the person to unlock, then check again. */
    UNLOCK_NEEDED,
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
    /** Contacts whose phones can't follow this account to a new phone yet: they haven't got its recovery cert. */
    val contactsWaiting: Int = 0,
    /** This setup replaces an earlier one (changing friends), which works until enough new friends are added. */
    val replacing: Boolean = false,
) {
    /** "No recovery yet" until enough friends are enrolled (ADR 0069). */
    val recoveryPossible: Boolean get() = phase == WordsPhase.READY || canFinish

    /** Some setup works now: this one, or the earlier one it replaces. */
    val somethingWorks: Boolean get() = recoveryPossible || replacing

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

/** Friends met on this new phone so far. [friendsNeeded] is 0 until the first friend's phone has said it. [metOn] has one entry per friend needed: a Unix time, or null if not met yet. */
data class RecoveryMeetings(val friendsNeeded: Int, val metOn: List<Long?>) {
    val friendsMet: Int get() = metOn.count { it != null }
    val allMet: Boolean get() = friendsNeeded > 0 && friendsMet >= friendsNeeded
}

/** A move of this account to a new phone, waiting out its 48 hours (ADR 0069). */
data class PendingMove(
    /** Unix seconds when the move takes effect unless cancelled. */
    val takesEffectAt: Long,
    /** A short fingerprint of the new key, shown so the person can compare it. */
    val newKeyFingerprint: String,
)

/** A recovery card from a contact, for a move to a new phone. */
data class ContactCard(
    val id: String,
    /** The contact's name, as this phone keeps it. */
    val personName: String,
    val newKeyFingerprint: String,
    /** Who passed the card on, if someone did (a friend in a shared chat); null if the card came directly. */
    val passedOnBy: String?,
    /** Unix seconds when the move takes effect. */
    val takesEffectAt: Long,
)

/** What went wrong with an answer or a recovery. The screens say each in plain words. */
enum class RecoveryProblem {
    /** The words don't fit the friends' pieces. Only seen after three friends answered. */
    WRONG_WORDS,

    /** A friend's phone no longer holds its piece (reset or changed). The friends already met still count. */
    FRIEND_CANNOT_HELP,

    /** The friend didn't approve in time. Asking again in the same meeting is fine. */
    FRIEND_DID_NOT_ANSWER,

    /** The account can't be recovered: the words are lost, or fewer than three friends were set up. */
    CANNOT_RECOVER,

    /** This friend's phone is Android 9 or 10: it can't keep a piece. The owner chooses another friend (ADR 0069). */
    FRIEND_TOO_OLD,

    /** The recovery saved on this new phone is from an older firl. Start again with the words. */
    SAVED_IN_OLDER_VERSION,

    /** The recovery saved on this new phone can't be read any more. Start again with the words. */
    SAVED_IS_DAMAGED;

    /** Only starting again helps: the friends already met must be met again. */
    val needsStartAgain: Boolean get() = this == SAVED_IN_OLDER_VERSION || this == SAVED_IS_DAMAGED
}

/** Thrown by [WordsRecovery.meetFriend] and the like; carries the kind for the screen. */
class WordsRecoveryProblem(val problem: RecoveryProblem) : Exception(problem.name)
