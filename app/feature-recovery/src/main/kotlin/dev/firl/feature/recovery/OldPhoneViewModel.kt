package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.PendingMove
import dev.firl.domain.WordsRecovery
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The old phone's warning: a move to a new phone is waiting, and it can be cancelled from here. */
data class OldPhoneState(
    val move: PendingMove? = null,
    val cancelled: Boolean = false,
    val busy: Boolean = false,
    val problem: String? = null,
) {
    /** "Takes effect in 47 hours 58 minutes", from [now] (Unix seconds). */
    fun timeLeft(now: Long): String? {
        val m = move ?: return null
        val seconds = (m.takesEffectAt - now).coerceAtLeast(0)
        return "${seconds / 3600} hours ${(seconds % 3600) / 60} minutes"
    }
}

/** The old phone's cancel screen (ADR 0069). Cancelling needs this phone's unlock, asked by the adapter. */
class OldPhoneViewModel(
    private val recovery: WordsRecovery,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(OldPhoneState())

    /** The screen's state. */
    val ui: StateFlow<OldPhoneState> = state.asStateFlow()

    init {
        refresh()
    }

    fun refresh() {
        viewModelScope.launch {
            val move = withContext(io) { recovery.pendingMove() }
            state.update { it.copy(move = move) }
        }
    }

    /** "Cancel the move": the phone's unlock runs, then the move is cancelled. */
    fun cancel() {
        state.update { it.copy(busy = true, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { recovery.cancelMove() }
                state.update { it.copy(cancelled = true, move = null) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            } finally {
                state.update { it.copy(busy = false) }
            }
        }
    }

    /** "This is me": the owner keeps the move. The core records the answer; the warning goes away. */
    fun keep() {
        state.update { it.copy(busy = true, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { recovery.keepPendingMove() }
                state.update { it.copy(move = null) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            } finally {
                state.update { it.copy(busy = false) }
            }
        }
    }
}
