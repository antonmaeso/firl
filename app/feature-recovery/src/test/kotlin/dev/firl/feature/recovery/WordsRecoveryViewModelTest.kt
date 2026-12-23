package dev.firl.feature.recovery

import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsShape
import dev.firl.testing.FakeWordsRecovery
import dev.firl.testing.MainDispatcher
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class WordsRecoveryViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private val phone = FakeWordsRecovery()

    private fun model(port: FakeWordsRecovery = phone) = WordsRecoveryViewModel(port, main.dispatcher)

    @Test
    fun noRecoveryYetUntilThreeFriendsAreEnrolled() {
        val model = model()
        model.beginSetup()
        val words = model.ui.value.words
        assertEquals(6, words.size, "six words by default")
        model.wordsConfirmed()
        model.enrolFriend("ana", words)
        model.enrolFriend("bo", words)
        assertEquals(WordsPhase.ENROLLING, model.ui.value.progress.phase)
        assertFalse(model.ui.value.progress.recoveryPossible)
        assertFalse(model.ui.value.progress.canFinish)
        assertEquals("No recovery yet: add 1 more friend(s)", model.ui.value.headline)

        model.enrolFriend("cy", words)
        assertTrue(model.ui.value.progress.canFinish)
        model.finishEnrolment()
        assertEquals(WordsPhase.READY, model.ui.value.progress.phase)
        assertEquals("Recovery works", model.ui.value.headline)
    }

    /** Changing friends is a new setup (ADR 0069): the earlier one counts until enough new friends are in. */
    @Test
    fun changingFriendsKeepsTheEarlierSetupUntilTheNewOneWorks() {
        val model = model()
        model.beginSetup()
        val words = model.ui.value.words
        listOf("ana", "bo", "cy").forEach { model.enrolFriend(it, words) }
        model.finishEnrolment()

        model.beginSetup()
        model.enrolFriend("di", model.ui.value.words)
        assertTrue(model.ui.value.progress.replacing)
        assertFalse(model.ui.value.progress.recoveryPossible)
        assertTrue(model.ui.value.progress.somethingWorks)
        model.keepEarlierSetup()
        assertEquals(WordsPhase.READY to false, model.ui.value.progress.run { phase to replacing })

        model.beginSetup()
        listOf("di", "ed", "flo").forEach { model.enrolFriend(it, model.ui.value.words) }
        assertFalse(model.ui.value.progress.replacing, "the new setup took over")
        assertTrue(model.ui.value.progress.recoveryPossible)
        model.keepEarlierSetup()
        assertTrue(model.ui.value.problem != null, "nothing to go back to")
    }

    @Test
    fun wordsLeaveTheStateOnceConfirmedAndNeverPrint() {
        val model = model()
        model.beginSetup()
        assertTrue(model.ui.value.words.isNotEmpty())
        assertFalse(model.ui.value.toString().contains("word1"), "words never appear in toString")
        model.wordsConfirmed()
        assertTrue(model.ui.value.words.isEmpty())
    }

    @Test
    fun aWrongWordSetsAProblemAndAddsNoFriend() {
        val model = model()
        model.beginSetup()
        model.enrolFriend("ana", listOf("nope"))
        assertEquals(0, phone.enrolled.size)
        assertEquals(0, model.ui.value.progress.friendsEnrolled)
        assertTrue(model.ui.value.problem != null)
        model.dismissProblem()
        assertNull(model.ui.value.problem)
    }

    @Test
    fun progressSurvivesANewScreenOnTheSamePhone() {
        val model = model()
        model.beginSetup()
        val words = model.ui.value.words
        model.enrolFriend("ana", words)
        model.enrolFriend("bo", words)
        // The app closes and opens again: a new view model reads the core's state.
        val reopened = model()
        assertEquals(2, reopened.ui.value.progress.friendsEnrolled)
        assertEquals(WordsPhase.ENROLLING, reopened.ui.value.progress.phase)
    }

    @Test
    fun shapeIsChosenBeforeSetupWithinTheRange() {
        val model = model()
        model.chooseShape(WordsShape(friendsChosen = 4, wordCount = 8))
        model.beginSetup()
        assertEquals(8, model.ui.value.words.size)
        assertEquals(4, model.ui.value.progress.shape.friendsChosen)
    }

    @Test
    fun finishingEarlyNeedsThreeFriends() {
        val model = model()
        model.beginSetup()
        model.enrolFriend("ana", model.ui.value.words)
        model.finishEnrolment()
        assertEquals(WordsPhase.ENROLLING, model.ui.value.progress.phase)
        assertTrue(model.ui.value.problem != null)
    }

    @Test
    fun runBlockingKeepsTheFakeHonest() = runBlocking {
        phone.beginSetup()
        assertEquals(WordsPhase.ENROLLING, phone.progress().phase)
    }
}
