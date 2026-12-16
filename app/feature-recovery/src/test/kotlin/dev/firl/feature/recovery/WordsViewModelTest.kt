package dev.firl.feature.recovery

import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class WordsViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private fun model(phone: FakeMessenger = FakeMessenger(), pick: () -> List<Int> = { listOf(2, 7, 24) }) =
        WordsViewModel(phone, main.dispatcher, pick)

    @Test
    fun theWordsAreShownThenThreeAreAskedBack() {
        val phone = FakeMessenger()
        val model = model(phone)
        assertEquals(WordsStep.SHOWING, model.ui.value.step)
        assertEquals(phone.recoveryWords, model.ui.value.words)
        assertEquals(1, phone.made, "made once")
        model.wroteThemDown()
        assertEquals(WordsStep.CHECKING, model.ui.value.step)
        assertEquals(2, model.ui.value.askingFor)
        model.answerChanged(" Word2 ")
        model.check()
        assertEquals(7, model.ui.value.askingFor)
        assertEquals("", model.ui.value.answer)
        model.answerChanged("word24")
        model.check()
        assertTrue(model.ui.value.wrong, "word 7 was asked for")
        assertEquals(7, model.ui.value.askingFor)
        model.answerChanged("word7")
        assertFalse(model.ui.value.wrong)
        model.check()
        model.answerChanged("word24")
        model.check()
        assertEquals(WordsStep.DONE, model.ui.value.step)
        assertEquals(emptyList(), model.ui.value.words, "not kept once checked")
        assertEquals(1, phone.made)
    }

    @Test
    fun theWordsCanBeSeenAgainWhileChecking() {
        val model = model()
        model.wroteThemDown()
        model.answerChanged("word2")
        model.check()
        model.seeAgain()
        assertEquals(WordsStep.SHOWING, model.ui.value.step)
        assertEquals(24, model.ui.value.words.size)
        model.wroteThemDown()
        assertEquals(0, model.ui.value.answered, "the check starts over")
        assertEquals(2, model.ui.value.askingFor)
    }

    /** 🔒 A log of the state can't show the words, nor an answer being typed. */
    @Test
    fun theStateNeverPrintsTheWords() {
        val phone = FakeMessenger()
        val model = model(phone)
        val shown = model.ui.value.toString()
        model.wroteThemDown()
        model.answerChanged("word2")
        for (text in listOf(shown, model.ui.value.toString())) {
            assertFalse(phone.recoveryWords.any { it in text }, text)
        }
    }

    @Test
    fun wordsThatCantBeMadeSaySo() {
        val phone = FakeMessenger().apply { recovery = RecoveryStatus(RecoveryState.SetUp(1), canRecover = false) }
        val model = model(phone)
        assertEquals(WordsStep.FAILED, model.ui.value.step)
        assertEquals("Recovery is already set up on this phone", model.ui.value.problem)
        model.wroteThemDown()
        assertEquals(WordsStep.FAILED, model.ui.value.step)
    }

    /** Until the first meeting, lost words can be replaced by new ones. */
    @Test
    fun newWordsReplaceUnusedOnes() {
        val phone = FakeMessenger().apply { recovery = RecoveryStatus(RecoveryState.SetUp(1), canRecover = true) }
        assertEquals(WordsStep.SHOWING, model(phone).ui.value.step)
    }

    @Test
    fun threeDifferentWordsAreAskedAtRandom() {
        val model = WordsViewModel(FakeMessenger(), main.dispatcher)
        model.wroteThemDown()
        val asking = model.ui.value.asking
        assertEquals(3, asking.toSet().size)
        assertTrue(asking.all { it in 1..24 })
        assertEquals(asking.sorted(), asking)
        assertNull(WordsState().askingFor)
    }
}
