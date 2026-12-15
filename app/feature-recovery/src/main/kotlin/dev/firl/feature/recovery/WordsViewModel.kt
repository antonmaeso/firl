package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Messenger
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.random.Random

/** Where setting up the recovery words is. */
enum class WordsStep {
    /** The core is making them. */
    MAKING,

    /** The 24 words, to write down. */
    SHOWING,

    /** "Check you saved them": a few of them typed back. */
    CHECKING,

    /** Checked: recovery is set up. */
    DONE,

    /** They couldn't be made (see the problem). */
    FAILED,
}

/**
 * What the words screen shows. [words] are a secret: [toString] leaves them
 * (and the [answer] being typed) out, so a log can't show them.
 */
data class WordsState(
    val step: WordsStep = WordsStep.MAKING,
    val words: List<String> = emptyList(),
    /** The words asked back, by number (from 1). */
    val asking: List<Int> = emptyList(),
    /** How many of [asking] were right so far. */
    val answered: Int = 0,
    val answer: String = "",
    /** The last answer wasn't the word asked for. */
    val wrong: Boolean = false,
    val problem: String? = null,
) {
    /** The word number asked for now, from 1; null when none is. */
    val askingFor: Int? get() = asking.getOrNull(answered)

    override fun toString() = "WordsState($step, ${words.size} words, $answered of ${asking.size} checked, wrong=$wrong)"
}

/**
 * Sets up recovery (roadmap 3.2, screen 1 and 8): the core makes the 24
 * words once and keeps none of them; they're shown here, on a screen no
 * screenshot can take (`:app`), then [CHECKS] of them, picked at random,
 * must be typed back. They live in this view model only until checked.
 *
 * [pick] chooses which words to ask for (numbers from 1), random by default.
 */
class WordsViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val pick: () -> List<Int> = { (1..WORDS).shuffled(Random.Default).take(CHECKS).sorted() },
) : ViewModel() {
    private val state = MutableStateFlow(WordsState())

    /** The screen's state. */
    val ui: StateFlow<WordsState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            state.value = try {
                val made = withContext(io) { messenger.setUpRecovery() }
                WordsState(WordsStep.SHOWING, made.words)
            } catch (e: Exception) {
                WordsState(WordsStep.FAILED, problem = e.forPeople())
            }
        }
    }

    /** They're on paper: ask some back. */
    fun wroteThemDown() = state.update {
        if (it.step != WordsStep.SHOWING) it else it.copy(step = WordsStep.CHECKING, asking = pick(), answered = 0, answer = "", wrong = false)
    }

    /** The answer field changed. */
    fun answerChanged(text: String) = state.update { it.copy(answer = text, wrong = false) }

    /** Checks the word typed: on to the next, or done after the last. */
    fun check() = state.update {
        val n = it.askingFor ?: return@update it
        if (it.answer.trim().lowercase() != it.words[n - 1]) return@update it.copy(wrong = true)
        val answered = it.answered + 1
        if (answered == it.asking.size) {
            // Checked: they aren't needed here any more.
            WordsState(WordsStep.DONE)
        } else {
            it.copy(answered = answered, answer = "", wrong = false)
        }
    }

    /** Shows the words again (while checking): start the check over afterwards. */
    fun seeAgain() = state.update {
        if (it.step != WordsStep.CHECKING) it else it.copy(step = WordsStep.SHOWING, answered = 0, answer = "", wrong = false)
    }

    override fun onCleared() {
        state.value = WordsState(state.value.step.takeIf { it == WordsStep.DONE } ?: WordsStep.FAILED)
    }

    companion object {
        /** How many recovery words there are. */
        const val WORDS = 24

        /** How many are asked back. */
        const val CHECKS = 3
    }
}
