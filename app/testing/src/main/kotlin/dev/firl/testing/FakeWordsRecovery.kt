package dev.firl.testing

import dev.firl.domain.ContactCard
import dev.firl.domain.PendingMove
import dev.firl.domain.RecoveryMeetings
import dev.firl.domain.RecoveryProblem
import dev.firl.domain.SetupWordsCheck
import dev.firl.domain.ShareRequest
import dev.firl.domain.WordsRecoveryProblem
import dev.firl.domain.WordsEntry
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsProgress
import dev.firl.domain.WordsRecovery
import dev.firl.domain.WordsShape
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.Flow

/** A words recovery that keeps everything in memory, for screen tests. The words are kept as a test would. */
class FakeWordsRecovery : WordsRecovery {
    var progressNow: WordsProgress = WordsProgress.NOT_SET_UP
    val enrolled = mutableListOf<String>()
    val requests = mutableListOf<ShareRequest>()
    val answered = mutableListOf<String>()
    val declined = mutableListOf<String>()
    /** Set by a test to choose the setup's words; beginSetup() also sets them. */
    var words: List<String> = emptyList()

    /** The next command throws this, once. */
    var failNext: Exception? = null

    private val changed = MutableSharedFlow<Unit>(extraBufferCapacity = 8)
    override val changes: Flow<Unit> get() = changed

    /** Simulates a change from the core (a friend answered). */
    suspend fun notifyChanged() = changed.emit(Unit)

    private fun maybeFail() {
        failNext?.let { failNext = null; throw it }
    }

    override fun progress(): WordsProgress = progressNow

    override fun setShape(shape: WordsShape) {
        maybeFail()
        progressNow = progressNow.copy(shape = shape)
    }

    override suspend fun beginSetup(): List<String> {
        maybeFail()
        if (earlier == null && progressNow.recoveryPossible) earlier = progressNow to words
        words = List(progressNow.shape.wordCount) { "word${it + 1}" }
        progressNow = progressNow.copy(phase = WordsPhase.ENROLLING, friendsEnrolled = 0, replacing = earlier != null)
        enrolled.clear()
        return words
    }

    /** The working setup being replaced, with its words, as the core keeps it. */
    private var earlier: Pair<WordsProgress, List<String>>? = null

    override fun keepEarlierSetup() {
        maybeFail()
        val (progress, oldWords) = checkNotNull(earlier) { "no earlier setup to go back to" }
        progressNow = progress
        words = oldWords
        earlier = null
    }

    /** Set by a test: the core refuses the words at enrolment, as the real core does for wrong words. */
    var refuseWords = false

    /** Set by a test: the core refuses the friend's phone as too old (Android 9 or 10). */
    var refuseTooOld = false

    override suspend fun enrolFriend(contactId: String, words: List<String>) {
        maybeFail()
        if (refuseTooOld) throw WordsRecoveryProblem(RecoveryProblem.FRIEND_TOO_OLD)
        if (refuseWords || words != this.words) throw WordsRecoveryProblem(RecoveryProblem.WRONG_WORDS)
        check(progressNow.phase == WordsPhase.ENROLLING) { "enrolment is closed" }
        enrolled += contactId
        progressNow = progressNow.copy(friendsEnrolled = enrolled.size)
        // Enough new friends: the new setup takes over.
        if (progressNow.recoveryPossible) {
            earlier = null
            progressNow = progressNow.copy(replacing = false)
        }
    }

    override suspend fun finishEnrolment() {
        maybeFail()
        check(progressNow.canFinish) { "too few friends enrolled" }
        progressNow = progressNow.copy(phase = WordsPhase.READY, enrolmentEndsAt = null)
    }

    override fun shareRequests(): List<ShareRequest> = requests.toList()

    override fun answerShareRequest(id: String) {
        maybeFail()
        answered += id
    }

    override fun declineShareRequest(id: String) {
        declined += id
        requests.removeAll { it.id == id }
    }

    var recoveryMode = false
    var meetingsNow = RecoveryMeetings(friendsNeeded = 3, metOn = listOf(null, null, null))
    var moveNow: PendingMove? = null
    val cards = mutableListOf<ContactCard>()
    val accepted = mutableListOf<String>()

    /** Makes the next [meetFriend] fail with this problem, once. */
    var problemNext: RecoveryProblem? = null

    override fun inRecoveryMode(): Boolean = recoveryMode

    override fun startRecoveryMode() {
        recoveryMode = true
    }

    override fun meetings(): RecoveryMeetings = meetingsNow

    override suspend fun enterRecoveryWords(words: List<String>) {
        maybeFail()
        check(words.size == 6) { "six words" }
        this.recoveryWords = words
        recoveryMode = true
    }

    var recoveryWords: List<String>? = null
        private set

    /** How many hold and ask steps ran, in order. */
    val steps = mutableListOf<String>()

    override suspend fun holdInMeeting() {
        maybeFail()
        steps += "hold"
    }

    override suspend fun askInMeeting(): Boolean {
        maybeFail()
        steps += "ask"
        return true
    }

    /** Set by a test: a recovery saved before the app was closed. */
    var savedRecovery = false

    /** Set by a test: the 48 hours on the new phone. */
    var waitNow: Long? = null

    /** Who this phone's person is helping, while the help screen is open. */
    var helping: String? = null

    /** Set by a test: this phone can't keep the owner's own key. */
    var ownerTooOld = false

    override suspend fun resumeRecovery(): Boolean {
        maybeFail()
        if (savedRecovery) recoveryMode = true
        return savedRecovery
    }

    override suspend fun finishRecovery() {
        maybeFail()
        waitNow = 1_766_572_800L
    }

    override fun cancelRecovery() {
        recoveryMode = false
        recoveryWords = null
        savedRecovery = false
        meetingsNow = RecoveryMeetings(friendsNeeded = 0, metOn = emptyList())
    }

    override fun waitEndsAt(): Long? = waitNow

    override fun openHelpFor(ownerId: String) {
        maybeFail()
        helping = ownerId
    }

    override fun closeHelp() {
        helping = null
    }

    override fun ownerPhoneFits(): Boolean = !ownerTooOld

    override suspend fun meetFriend() {
        maybeFail()
        problemNext?.let { problemNext = null; throw WordsRecoveryProblem(it) }
        check(recoveryWords != null) { "the words aren't entered" }
        val index = meetingsNow.metOn.indexOfFirst { it == null }
        check(index >= 0) { "all friends are met" }
        meetingsNow = meetingsNow.copy(metOn = meetingsNow.metOn.toMutableList().also { it[index] = 1_766_400_000L })
        if (meetingsNow.allMet) moveNow = PendingMove(takesEffectAt = 1_766_572_800L, newKeyFingerprint = "7F3A 91C2 B4E0")
    }

    override fun pendingMove(): PendingMove? = moveNow

    /** Set by a test to stand for the old phone's cancel. */
    var cancelledNow = false

    override fun moveCancelled(): Boolean = cancelledNow

    override suspend fun cancelMove() {
        maybeFail()
        moveNow = null
    }

    override suspend fun keepPendingMove() {
        maybeFail()
        moveNow = null
    }

    override fun contactCards(): List<ContactCard> = cards.toList()

    override fun acceptContactCard(id: String) {
        accepted += id
        cards.removeAll { it.id == id }
    }

    /** Set by a test: the owner's unlock wasn't given in time. */
    var unlockNeeded = false

    /** Set by a test: this phone is too old to keep a friend's piece. */
    var friendTooOld = false

    override fun friendCanKeepPiece(): Boolean = !friendTooOld

    /** Set by a test: the check itself fails. */
    var checkFails: Exception? = null

    override suspend fun wordsFitSetup(words: List<String>): SetupWordsCheck = when {
        checkFails != null -> throw checkFails!!
        unlockNeeded -> SetupWordsCheck.UNLOCK_NEEDED
        words == this.words -> SetupWordsCheck.FITS
        else -> SetupWordsCheck.NOT_THESE_WORDS
    }

    override fun checkWords(words: List<String>, wanted: Int): WordsEntry {
        // The fake knows every word except "nope" and blanks.
        val unknown = words.indices.filter { words[it].isBlank() || words[it] == "nope" }.map { it + 1 }
        return WordsEntry(wanted, unknown, complete = words.size == wanted && unknown.isEmpty())
    }
}
