package dev.firl.feature.recovery

import dev.firl.domain.FirlProblem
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

class RecoverViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private val phone = FakeMessenger()
    private val all get() = phone.recoveryWords.joinToString(" ")

    private fun model() = RecoverViewModel(phone, main.dispatcher)

    @Test
    fun wordsAreCheckedOneByOneAsTheyAreFinished() {
        val model = model()
        assertTrue(model.ui.value.checked && model.ui.value.allowed)
        model.typed("Word1 ")
        assertEquals(listOf("word1"), model.ui.value.words)
        assertEquals("", model.ui.value.typing)
        model.typed("word2")
        assertEquals(1, model.ui.value.words.size, "not finished yet")
        assertEquals(2, model.ui.value.wordNumber)
        model.finishWord()
        assertEquals(listOf("word1", "word2"), model.ui.value.words)
        assertNull(model.ui.value.addsUp, "fewer than 24")
        assertFalse(model.ui.value.canRecover)
    }

    /**
     * A field that hasn't shown what is left yet (fast typing, or
     * scripts/phone-tests.py) goes on from its old text: no word twice.
     */
    @Test
    fun aFieldThatHasntCaughtUpCountsNoWordTwice() {
        val model = model()
        model.typed("word1 ")
        model.typed("word1 w")
        model.typed("word1 word2")
        assertEquals(Pair(listOf("word1"), "word2"), model.ui.value.words to model.ui.value.typing)
        model.typed("word1 word2 ")
        model.typed("word1 word2 ")
        assertEquals(listOf("word1", "word2"), model.ui.value.words)
        // The field caught up: the same word again is a new word.
        model.typed("w")
        model.typed("word2 ")
        assertEquals(listOf("word1", "word2", "word2"), model.ui.value.words)
        // A typo found while the field is behind stays, with what follows.
        model.typed("word2 wrod ")
        model.typed("word2 wrod x")
        assertEquals("wrod x", model.ui.value.typing)
        assertEquals(3, model.ui.value.words.size)
    }

    @Test
    fun aWordThatIsntARecoveryWordStaysInTheField() {
        val model = model()
        model.typed("word1 wrod2 word3 ")
        assertEquals(listOf("word1"), model.ui.value.words)
        assertEquals("wrod2 word3", model.ui.value.typing)
        assertEquals("Word 2 isn't a recovery word: check its spelling", model.ui.value.problem)
        model.typed("word2 word3 ")
        assertEquals(listOf("word1", "word2", "word3"), model.ui.value.words)
        assertNull(model.ui.value.problem)
    }

    /** Typed (or pasted) all at once, as scripts/phone-tests.py does. */
    @Test
    fun allTheWordsAtOnceRecover() {
        val model = model()
        model.typed(all)
        assertEquals(23, model.ui.value.words.size)
        model.finishWord()
        assertEquals(true, model.ui.value.addsUp)
        assertTrue(model.ui.value.canRecover)
        model.typed("word1 ")
        assertEquals(24, model.ui.value.words.size, "no more than 24")
        model.recover()
        assertEquals(listOf(all), phone.recovered)
        assertTrue(model.ui.value.started)
        assertEquals(emptyList(), model.ui.value.words, "not kept once started")
        assertTrue(phone.recovery.state is RecoveryState.Recovering)
    }

    @Test
    fun wordsThatDontAddUpCanBeFixed() {
        val model = model()
        val wrong = phone.recoveryWords.toMutableList().apply { this[4] = "word6" }
        model.typed(wrong.joinToString(" ") + " ")
        assertEquals(false, model.ui.value.addsUp)
        assertFalse(model.ui.value.canRecover)
        model.recover()
        assertEquals(emptyList(), phone.recovered)
        model.edit(4)
        assertEquals(Triple(4, "word6", 5), Triple(model.ui.value.editing, model.ui.value.typing, model.ui.value.wordNumber))
        model.typed("word5 ")
        assertNull(model.ui.value.editing)
        assertEquals(phone.recoveryWords, model.ui.value.words)
        assertEquals(true, model.ui.value.addsUp)
    }

    @Test
    fun undoTakesBackTheLastWordOrStopsEditing() {
        val model = model()
        model.typed("word1 word2 ")
        model.edit(0)
        model.undo()
        assertEquals(Triple(null, "", 2), Triple(model.ui.value.editing, model.ui.value.typing, model.ui.value.words.size))
        model.undo()
        assertEquals(listOf("word1"), model.ui.value.words)
        model.undo()
        model.undo()
        assertEquals(emptyList(), model.ui.value.words)
        model.edit(3)
        assertNull(model.ui.value.editing, "no such word")
    }

    /** A phone someone knows can't recover: the screen says to use a new one. */
    @Test
    fun aPhoneSomeoneKnowsIsToldToUseANewOne() {
        phone.recovery = RecoveryStatus(RecoveryState.SetUp(1), canRecover = false)
        val model = model()
        assertFalse(model.ui.value.allowed)
        model.typed("$all ")
        model.recover()
        assertEquals(emptyList(), phone.recovered)
    }

    @Test
    fun aRecoveryThatForgotItsWordsResumes() {
        phone.recovery = RecoveryStatus(RecoveryState.Recovering(1, needsWords = true), canRecover = false)
        val model = model()
        assertTrue(model.ui.value.allowed && model.ui.value.resuming)
    }

    @Test
    fun aFailedRecoveryIsShownAndKeepsTheWords() {
        val model = model()
        model.typed("$all ")
        phone.refuse = FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "recover on a new, empty phone")
        model.recover()
        assertFalse(model.ui.value.recovering)
        assertEquals("This phone already has its own friends or chats: recover on a new phone", model.ui.value.problem)
        assertEquals(24, model.ui.value.words.size)
        phone.refuse = null
        model.recover()
        assertTrue(model.ui.value.started)
    }

    /** 🔒 A log of the state can't show the words. */
    @Test
    fun theStateNeverPrintsTheWords() {
        val model = model()
        model.typed("word1 word2")
        val text = model.ui.value.toString()
        assertFalse("word1" in text || "word2" in text, text)
    }

    /** With all 24 typed the field goes (and the screen closes the keyboard); changing one brings it back. */
    @Test
    fun theFieldGoesOnceAllTheWordsAreTyped() {
        val model = model()
        assertTrue(model.ui.value.asksForWord)
        model.typed("$all ")
        assertEquals(24, model.ui.value.words.size)
        assertFalse(model.ui.value.asksForWord)
        model.edit(3)
        assertTrue(model.ui.value.asksForWord)
        model.undo()
        assertFalse(model.ui.value.asksForWord)
        model.undo()
        assertTrue(model.ui.value.asksForWord, "23 words: the next one is asked")
    }
}
