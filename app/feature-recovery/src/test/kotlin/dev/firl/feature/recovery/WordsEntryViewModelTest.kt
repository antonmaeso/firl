package dev.firl.feature.recovery

import dev.firl.testing.FakeWordsRecovery
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class WordsEntryViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private fun readyPhone(): Pair<FakeWordsRecovery, WordsRecoveryViewModel> {
        val phone = FakeWordsRecovery()
        val model = WordsRecoveryViewModel(phone, main.dispatcher)
        model.beginSetup()
        return phone to model
    }

    @Test
    fun aWordNotInTheListIsRefusedAndNobodyIsAdded() {
        val (_, model) = readyPhone()
        model.typeWords(listOf("word1", "nope", "word3", "word4", "word5", "word6"))
        model.addFriendWithTypedWords("ana")
        assertEquals(WordsEntryProblem.NOT_IN_LIST, model.ui.value.entryProblem)
        assertEquals(listOf(2), model.ui.value.unknownAt)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
        assertEquals(6, model.ui.value.typed.size, "the typed words stay so the person can fix them")
    }

    @Test
    fun wordsThatAreNotThisSetupAreRefusedBeforeAnythingIsSent() {
        val (phone, model) = readyPhone()
        phone.words = List(6) { "other${it + 1}" }
        model.typeWords(List(6) { "word${it + 1}" })
        model.addFriendWithTypedWords("ana")
        assertEquals(WordsEntryProblem.NOT_THESE_WORDS, model.ui.value.entryProblem)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
    }

    @Test
    fun anUnlockThatIsNotGivenAsksForTheUnlockAndSendsNothing() {
        val (phone, model) = readyPhone()
        phone.unlockNeeded = true
        model.typeWords(List(6) { "word${it + 1}" })
        model.addFriendWithTypedWords("ana")
        assertEquals("Unlock the phone, then try again", model.ui.value.problem)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
        assertEquals(6, model.ui.value.typed.size)
    }

    @Test
    fun aRefusedEnrolmentKeepsTheTypedWordsForARetype() {
        val (phone, model) = readyPhone()
        phone.refuseWords = true
        model.typeWords(List(6) { "word${it + 1}" })
        model.addFriendWithTypedWords("ana")
        assertEquals(WordsEntryProblem.NOT_THESE_WORDS, model.ui.value.entryProblem)
        assertEquals(6, model.ui.value.typed.size)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
    }

    @Test
    fun rightWordsAddTheFriendAndClearTheTypedWords() {
        val (_, model) = readyPhone()
        model.typeWords(List(6) { "word${it + 1}" })
        model.addFriendWithTypedWords("ana")
        assertEquals(1, model.ui.value.progress.friendsEnrolled)
        assertTrue(model.ui.value.typed.isEmpty())
        assertEquals(null, model.ui.value.entryProblem)
    }

    /** For example no key on this phone: said on the screen, and the button works again. */
    @Test
    fun aCheckThatFailsIsShown() {
        val (phone, model) = readyPhone()
        model.typeWords(List(6) { "word${it + 1}" })
        phone.checkFails = IllegalStateException("no friend key attached")
        model.checkTypedWords { error("nobody may be met") }
        assertTrue(model.ui.value.problem != null)
        assertEquals(false, model.ui.value.busy)
    }

    @Test
    fun clearingDropsTheTypedWords() {
        val (_, model) = readyPhone()
        model.typeWords(List(6) { "word${it + 1}" })
        model.clearTyped()
        assertTrue(model.ui.value.typed.isEmpty())
    }

    @Test
    fun theStateTextLeavesOutTheTypedWords() {
        val (_, model) = readyPhone()
        model.typeWords(listOf("secretword"))
        assertTrue(!model.ui.value.toString().contains("secretword"))
    }

    @Test
    fun aFriendTooOldToEnrolSaysToChooseAnotherFriend() {
        val (phone, model) = readyPhone()
        phone.refuseTooOld = true
        model.typeWords(List(6) { "word${it + 1}" })
        model.addFriendWithTypedWords("ben")
        assertEquals(TOO_OLD_TO_ENROL, model.ui.value.problem)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
        assertEquals(6, model.ui.value.typed.size, "the words stay for another friend")
    }

    @Test
    fun checkingBeforeTheMeetingRunsTheCallbackAndEnrolsNobody() {
        val (_, model) = readyPhone()
        var ready = false
        model.typeWords(List(6) { "word${it + 1}" })
        model.checkTypedWords { ready = true }
        assertTrue(ready)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
        assertEquals(6, model.ui.value.typed.size, "the words wait for the meeting")
    }
}
