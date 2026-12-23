package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsProgress
import dev.firl.domain.RecoveryProblem
import dev.firl.domain.SetupWordsCheck
import dev.firl.domain.WordsRecovery
import dev.firl.domain.WordsRecoveryProblem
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
    /** The words typed in for the friend in front of the owner. Kept in memory only, never logged. */
    val typed: List<String> = emptyList(),
    /** Which typed words are not in the list (1-based positions). */
    val unknownAt: List<Int> = emptyList(),
    val entryProblem: WordsEntryProblem? = null,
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

    override fun toString() = "WordsRecoveryState(${progress.phase}, ${progress.friendsEnrolled} enrolled, words=${words.size}, typed=${typed.size}, busy=$busy)"
}

/** Said when the friend's phone is too old to keep a piece (ADR 0069). */
const val TOO_OLD_TO_ENROL = "That friend’s phone is Android 9 or 10, so it can’t keep a recovery piece. Choose another friend."

/** Why a friend was not added from the typed words. Nothing is sent in any of these cases. */
enum class WordsEntryProblem {
    /** A word is not in the word list. */
    NOT_IN_LIST,
    /** Every word is in the list, but these are not the words of this setup. */
    NOT_THESE_WORDS,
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

    /** Makes new words, for [shape] if given: the screen shows them once, and the person confirms them before any friend. */
    fun beginSetup(shape: WordsShape? = null) = command {
        shape?.let { recovery.setShape(it) }
        val words = recovery.beginSetup()
        state.update { it.copy(words = words) }
    }

    /** The person confirmed the words are written down: the words leave the screen. */
    fun wordsConfirmed() = state.update { it.copy(words = emptyList()) }

    /** Drops the new setup and goes back to the earlier one, which still works. */
    fun keepEarlierSetup() = command { recovery.keepEarlierSetup() }

    /** Enrols one friend, at the meeting, with the words typed in. */
    fun enrolFriend(contactId: String, words: List<String>) = command { recovery.enrolFriend(contactId, words) }

    /** The words typed in so far, for the friend who is coming. Stays in memory only. */
    fun typeWords(words: List<String>) = state.update { it.copy(typed = words, unknownAt = emptyList(), entryProblem = null) }

    /**
     * Checks the typed words, then enrols [contactId]. The core refuses wrong words at enrolment,
     * before anything is sent; that refusal comes back as "these aren't the words you chose", and the
     * typed words stay so the person can type them again in the same meeting. While the core has no
     * words-only check, a phone that can't check yet still goes on (the enrolment check decides).
     */
    fun addFriendWithTypedWords(contactId: String) = runChecks { words ->
        state.update { it.copy(busy = true) }
        try {
            withContext(io) { recovery.enrolFriend(contactId, words) }
            // The typed words leave the state only once the friend is added.
            state.update { it.copy(typed = emptyList(), unknownAt = emptyList()) }
        } catch (e: WordsRecoveryProblem) {
            when (e.problem) {
                RecoveryProblem.WRONG_WORDS -> state.update { it.copy(entryProblem = WordsEntryProblem.NOT_THESE_WORDS) }
                RecoveryProblem.FRIEND_TOO_OLD -> state.update { it.copy(problem = TOO_OLD_TO_ENROL) }
                else -> state.update { it.copy(problem = e.forPeople()) }
            }
        } catch (e: Exception) {
            state.update { it.copy(problem = e.forPeople()) }
        } finally {
            val progress = withContext(io) { recovery.progress() }
            state.update { it.copy(busy = false, progress = progress) }
        }
    }

    /**
     * Checks the typed words before the friend is met, then runs [onReady]. Nothing is sent here: the
     * friend is added when the meeting hands over the person (see [addFriendWithTypedWords]).
     */
    fun checkTypedWords(onReady: () -> Unit) = runChecks { onReady() }

    /** The checks shared by both: the words are in the list, are this setup's, and the owner unlocked. */
    private fun runChecks(onFits: suspend (List<String>) -> Unit) {
        val words = state.value.typed
        val wanted = state.value.progress.shape.wordCount
        state.update { it.copy(busy = true, entryProblem = null) }
        viewModelScope.launch {
            val (entry, fits) = try {
                withContext(io) {
                    val entry = recovery.checkWords(words, wanted)
                    entry to if (entry.complete && entry.unknown.isEmpty()) recovery.wordsFitSetup(words) else null
                }
            } catch (e: Exception) {
                state.update { it.copy(busy = false, problem = e.forPeople()) }
                return@launch
            }
            if (!entry.complete || entry.unknown.isNotEmpty()) {
                state.update { it.copy(busy = false, entryProblem = WordsEntryProblem.NOT_IN_LIST, unknownAt = entry.unknown) }
                return@launch
            }
            when (fits) {
                SetupWordsCheck.NOT_THESE_WORDS -> {
                    state.update { it.copy(busy = false, entryProblem = WordsEntryProblem.NOT_THESE_WORDS) }
                    return@launch
                }
                SetupWordsCheck.UNLOCK_NEEDED -> {
                    state.update { it.copy(busy = false, problem = "Unlock the phone, then try again") }
                    return@launch
                }
                SetupWordsCheck.FITS, null -> state.update { it.copy(busy = false) }
            }
            onFits(words)
        }
    }

    /** Drops the typed words: when the friend is added, the screen closes, or the app goes to the background. */
    fun clearTyped() = state.update { it.copy(typed = emptyList(), unknownAt = emptyList(), entryProblem = null) }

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
