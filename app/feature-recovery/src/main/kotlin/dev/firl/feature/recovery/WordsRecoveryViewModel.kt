package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsProgress
import dev.firl.domain.WordsRecovery
import dev.firl.domain.WordsShape
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What the owner's recovery screens show: progress, the friends enrolled so far, and the
 * words the person must write down. [words] is a secret: [toString] leaves it out.
 */
data class WordsRecoveryState(
    val progress: WordsProgress = WordsProgress.NOT_SET_UP,
    /** Shown once, right after setup begins; cleared when the setup ends or the screen closes. */
    val words: List<String> = emptyList(),
    val busy: Boolean = false,
    val problem: String? = null,
) {
    /** Shows the progress line: "No recovery yet" until three friends are enrolled (ADR 0069). */
    val headline: String
        get() = when (progress.phase) {
            WordsPhase.NOT_SET_UP -> "No recovery set up"
            WordsPhase.ENROLLING ->
                if (progress.recoveryPossible) "Recovery works" else "No recovery yet: add ${progress.friendsStillNeeded} more friend(s)"
            WordsPhase.READY -> "Recovery works"
        }

    override fun toString() = "WordsRecoveryState(${progress.phase}, ${progress.friendsEnrolled} enrolled, words=${words.size}, busy=$busy)"
}

/**
 * The owner's words-and-friends setup (ADR 0069). The state lives in the core, so
 * re-reading [WordsRecovery.progress] after each command gives the same answer after the
 * app or the phone restarts; friends can be met on different days.
 */
class WordsRecoveryViewModel(
    private val recovery: WordsRecovery,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(WordsRecoveryState())

    /** The screen's state. */
    val ui: StateFlow<WordsRecoveryState> = state.asStateFlow()

    init {
        refresh()
    }

    /** Reads the progress again (after a change, or when the screen opens). */
    fun refresh() {
        viewModelScope.launch {
            val progress = withContext(io) { recovery.progress() }
            state.update { it.copy(progress = progress) }
        }
    }

    fun chooseShape(shape: WordsShape) = command { recovery.setShape(shape) }

    /** Makes new words: the screen shows them once, and the person confirms them before any friend. */
    fun beginSetup() = command {
        val words = recovery.beginSetup()
        state.update { it.copy(words = words) }
    }

    /** The person confirmed the words are written down: the words leave the screen. */
    fun wordsConfirmed() = state.update { it.copy(words = emptyList()) }

    /** Enrols one friend, at the meeting, with the words typed in. */
    fun enrolFriend(contactId: String, words: List<String>) = command { recovery.enrolFriend(contactId, words) }

    /** Ends enrolment with the friends enrolled so far (three or more). */
    fun finishEnrolment() = command { recovery.finishEnrolment() }

    fun dismissProblem() = state.update { it.copy(problem = null) }

    private fun command(block: suspend () -> Unit) {
        state.update { it.copy(busy = true, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { block() }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            } finally {
                val progress = withContext(io) { recovery.progress() }
                state.update { it.copy(busy = false, progress = progress) }
            }
        }
    }
}
