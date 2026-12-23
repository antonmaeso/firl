package dev.firl.feature.recovery

import dev.firl.domain.RecoveryProblem
import dev.firl.domain.WordsRecoveryProblem
import dev.firl.testing.FakeWordsRecovery
import dev.firl.testing.MainDispatcher
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class NewPhoneViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private val words = listOf("harbor", "lantern", "quill", "meadow", "copper", "tundra")

    private fun typeAll(model: NewPhoneViewModel, list: List<String> = words) =
        list.forEachIndexed { i, w -> model.typeWord(i, w) }

    @Test
    fun recoveryModeStartsFromTheFirstScreen() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        assertFalse(model.ui.value.inRecovery)
        model.startRecovery()
        assertTrue(model.ui.value.inRecovery)
        assertTrue(phone.recoveryMode)
    }

    @Test
    fun wordsAreEnteredOnceAndKeptOutOfTheState() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        model.startRecovery()
        typeAll(model)
        model.enterWords()
        assertEquals(words, phone.recoveryWords)
        assertTrue(model.ui.value.wordsEntered)
        assertTrue(model.ui.value.typed.all { it.isEmpty() }, "typed words are cleared once kept")
        assertFalse(model.ui.value.toString().contains("harbor"))
    }

    @Test
    fun wordsNotInTheListAreRefusedBeforeAnything() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        typeAll(model, listOf("nope", "lantern", "quill", "meadow", "copper", "tundra"))
        model.enterWords()
        assertNull(phone.recoveryWords)
        assertNotNull(model.ui.value.note)
    }

    @Test
    fun friendsAreMetOneAtATimeAndProgressIsKept() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        typeAll(model)
        model.enterWords()
        model.meetFriend()
        assertEquals("1 of 3 friends met", model.ui.value.progressLine)
        // The app closes and opens again: the core keeps the meeting.
        val reopened = NewPhoneViewModel(phone, main.dispatcher)
        assertEquals(1, reopened.ui.value.meetings.friendsMet)
        model.meetFriend()
        assertNull(model.ui.value.move, "no move until three friends have met")
        model.meetFriend()
        assertNotNull(model.ui.value.move, "the 48-hour move starts when three friends have met")
    }

    @Test
    fun wrongWordsAreShownAsAProblemNotAFailure() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        typeAll(model)
        model.enterWords()
        phone.problemNext = RecoveryProblem.WRONG_WORDS
        model.meetFriend()
        assertEquals(RecoveryProblem.WRONG_WORDS, model.ui.value.problem)
        assertEquals(0, model.ui.value.meetings.friendsMet, "the friend doesn't count")
        model.dismissProblem()
        assertNull(model.ui.value.problem)
    }

    @Test
    fun holdThenAskAreSeparateStepsInOrder() {
        val phone = FakeWordsRecovery()
        runBlocking {
            phone.holdInMeeting()
            phone.askInMeeting()
        }
        assertEquals(listOf("hold", "ask"), phone.steps)
    }

    @Test
    fun aFriendWhoCannotHelpStillLeavesTheOthersCounted() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        typeAll(model)
        model.enterWords()
        model.meetFriend()
        phone.problemNext = RecoveryProblem.FRIEND_CANNOT_HELP
        model.meetFriend()
        assertEquals(RecoveryProblem.FRIEND_CANNOT_HELP, model.ui.value.problem)
        assertEquals(1, model.ui.value.meetings.friendsMet)
    }

    @Test
    fun aRecoverySavedBeforeTheAppClosedGoesOnWithoutTheWords() {
        val phone = FakeWordsRecovery().apply { savedRecovery = true }
        val model = NewPhoneViewModel(phone, main.dispatcher)
        model.startRecovery()
        assertTrue(model.ui.value.inRecovery)
        assertNull(phone.recoveryWords, "the words weren't asked for")
    }

    @Test
    fun aSavedRecoveryThatCantGoOnIsStartedAgain() {
        val phone = FakeWordsRecovery().apply {
            savedRecovery = true
            failNext = WordsRecoveryProblem(RecoveryProblem.SAVED_IN_OLDER_VERSION)
        }
        val model = NewPhoneViewModel(phone, main.dispatcher)
        model.startRecovery()
        assertEquals(RecoveryProblem.SAVED_IN_OLDER_VERSION, model.ui.value.problem)
        assertTrue(phone.savedRecovery, "kept until the person starts again")
        model.startOver()
        assertFalse(phone.savedRecovery)
        assertNull(model.ui.value.problem)
        assertTrue(model.ui.value.started, "the words come next")
    }

    @Test
    fun startingOverErasesTheWordsAndAsksForThemAgain() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        model.startRecovery()
        typeAll(model)
        model.enterWords()
        model.startOver()
        assertNull(phone.recoveryWords)
        assertFalse(model.ui.value.inRecovery)
        assertTrue(model.ui.value.started, "the words come next, not the first screen")
    }

    @Test
    fun theNewPhoneShowsItsOwn48Hours() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        assertNull(model.ui.value.waitLeft(0))
        model.finish()
        val ends = model.ui.value.waitEndsAt!!
        assertEquals("48 hours", model.ui.value.waitLeft(ends - 48 * 3600))
        assertEquals("less than an hour", model.ui.value.waitLeft(ends - 60))
        assertNull(model.ui.value.move, "the old phone's warning isn't for this phone")
    }

    @Test
    fun anOldPhoneCancelShowsTheCancelledState() {
        val phone = FakeWordsRecovery()
        val model = NewPhoneViewModel(phone, main.dispatcher)
        assertFalse(model.ui.value.cancelled)
        phone.cancelledNow = true
        model.refresh()
        assertTrue(model.ui.value.cancelled)
    }
}
