package dev.firl.testing

import dev.firl.domain.ShareRequest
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
    var words: List<String> = emptyList()
        private set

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
        words = List(progressNow.shape.wordCount) { "word${it + 1}" }
        progressNow = progressNow.copy(phase = WordsPhase.ENROLLING, friendsEnrolled = 0)
        enrolled.clear()
        return words
    }

    override suspend fun enrolFriend(contactId: String, words: List<String>) {
        maybeFail()
        check(words == this.words) { "the words don't match this setup" }
        check(progressNow.phase == WordsPhase.ENROLLING) { "enrolment is closed" }
        enrolled += contactId
        progressNow = progressNow.copy(friendsEnrolled = enrolled.size)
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

    override suspend fun recoverWithWords(words: List<String>) {
        maybeFail()
        check(words == this.words) { "the words don't match" }
    }

    override fun checkWords(words: List<String>, wanted: Int): WordsEntry {
        val unknown = words.indices.filter { !words[it].startsWith("word") }.map { it + 1 }
        return WordsEntry(wanted, unknown, complete = words.size == wanted && unknown.isEmpty())
    }
}
