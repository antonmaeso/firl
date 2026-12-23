package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.PendingMove
import dev.firl.domain.RecoveryMeetings
import dev.firl.domain.RecoveryProblem
import dev.firl.domain.WordsRecovery
import dev.firl.domain.WordsRecoveryProblem
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the new phone's recovery screens show. The typed words are a secret: [toString] leaves them out. */
data class NewPhoneState(
    /** Recovery mode is on: the first screen was answered "Recover my account". */
    val inRecovery: Boolean = false,
    /** "Recover my account" was tapped here: the words come next, unless a saved recovery went on. */
    val started: Boolean = false,
    /** The six words, as typed. */
    val typed: List<String> = List(WORD_COUNT) { "" },
    /** The words are entered and kept on this phone for the friends' meetings. */
    val wordsEntered: Boolean = false,
    val meetings: RecoveryMeetings = RecoveryMeetings(friendsNeeded = 3, metOn = listOf(null, null, null)),
    /** The 48-hour move, once three friends have met. */
    val move: PendingMove? = null,
    /** This new phone's own 48 hours: Unix seconds when they end, or null. */
    val waitEndsAt: Long? = null,
    /** The old phone cancelled the move: recovery stopped. */
    val cancelled: Boolean = false,
    val problem: RecoveryProblem? = null,
    /** A plain-words note when a problem has no kind (for example, no network). */
    val note: String? = null,
    val busy: Boolean = false,
) {
    /** Words are complete when every box has a word. The check against the list happens at entry. */
    val wordsComplete: Boolean get() = typed.all { it.isNotBlank() }

    /** "1 of 3 friends met" wording, never "missing" or "failed" (ADR 0069). */
    val progressLine: String
        get() = "${meetings.friendsMet} of ${meetings.friendsNeeded} friends met"

    override fun toString() =
        "NewPhoneState(inRecovery=$inRecovery, wordsEntered=$wordsEntered, met=${meetings.friendsMet}, " +
            "move=${move != null}, problem=$problem, busy=$busy)"

    /** What is left of this phone's wait, in hours; null when no wait is running. */
    fun waitLeft(now: Long): String? = waitEndsAt?.let {
        val hours = (it - now + 3599) / 3600
        if (hours > 1) "$hours hours" else "less than an hour"
    }

    companion object {
        /** The words used in this version of the design (six). */
        const val WORD_COUNT = 6
    }
}

/**
 * The new phone's recovery (ADR 0069): recovery mode, the words once, friends met one at a
 * time on any day, then the 48-hour wait. Progress is kept by the core, so reopening the app
 * returns to where the person was.
 */
class NewPhoneViewModel(
    private val recovery: WordsRecovery,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(NewPhoneState())

    /** The screen's state. */
    val ui: StateFlow<NewPhoneState> = state.asStateFlow()

    init {
        refresh()
    }

    /** Reads recovery mode, the meetings and any pending move again. */
    fun refresh() {
        viewModelScope.launch {
            val snapshot = withContext(io) {
                read()
            }
            state.update {
                it.with(snapshot)
            }
        }
    }

    private fun read() = Refreshed(
        recovery.inRecoveryMode(),
        recovery.meetings(),
        recovery.pendingMove(),
        recovery.waitEndsAt(),
        recovery.moveCancelled(),
    )

    private fun NewPhoneState.with(r: Refreshed) = copy(
        inRecovery = r.inRecovery,
        meetings = r.meetings,
        move = r.move,
        waitEndsAt = r.waitEndsAt,
        cancelled = r.cancelled,
    )

    /**
     * "Recover my account" on the first screen: goes on with a recovery saved on this phone (the
     * person unlocks), or else asks for the words.
     */
    fun startRecovery() = command {
        if (!recovery.resumeRecovery()) recovery.startRecoveryMode()
        state.update { it.copy(started = true) }
    }

    /** Every friend has answered but the 48 hours haven't started (it failed before): starts them. */
    fun finish() = command { recovery.finishRecovery() }

    /** Erases the words and the answers on this phone, to type the words again. */
    fun startOver() = command {
        recovery.cancelRecovery()
        state.update { it.copy(started = true, wordsEntered = false) }
    }

    /** Drops the typed words, when the app goes to the background. */
    fun clearTyped() = state.update { it.copy(typed = List(NewPhoneState.WORD_COUNT) { "" }) }

    fun typeWord(index: Int, value: String) = state.update { s ->
        s.copy(typed = s.typed.mapIndexed { i, w -> if (i == index) value.trim().lowercase() else w })
    }

    /** The person has typed the words and asks to go on. Words that don't fit the list are refused now. */
    fun enterWords() {
        val words = state.value.typed
        val check = recovery.checkWords(words, NewPhoneState.WORD_COUNT)
        if (!check.complete) {
            state.update { it.copy(note = "Check word ${check.unknown.firstOrNull() ?: words.indexOfFirst { w -> w.isBlank() } + 1}") }
            return
        }
        command {
            recovery.enterRecoveryWords(words)
            state.update { it.copy(wordsEntered = true, typed = List(NewPhoneState.WORD_COUNT) { "" }) }
        }
    }

    /** One friend has helped, at the meeting. */
    fun meetFriend() = command {
        recovery.meetFriend()
    }

    fun dismissProblem() = state.update { it.copy(problem = null, note = null) }

    private fun command(block: suspend () -> Unit) {
        state.update { it.copy(busy = true, problem = null, note = null) }
        viewModelScope.launch {
            try {
                withContext(io) { block() }
            } catch (e: WordsRecoveryProblem) {
                state.update { it.copy(problem = e.problem) }
            } catch (e: Exception) {
                state.update { it.copy(note = e.forPeople()) }
            } finally {
                val snapshot = withContext(io) { read() }
                state.update { it.with(snapshot).copy(busy = false) }
            }
        }
    }
}

/** What one refresh reads from the port. */
private data class Refreshed(
    val inRecovery: Boolean,
    val meetings: RecoveryMeetings,
    val move: PendingMove?,
    val waitEndsAt: Long?,
    val cancelled: Boolean,
)
