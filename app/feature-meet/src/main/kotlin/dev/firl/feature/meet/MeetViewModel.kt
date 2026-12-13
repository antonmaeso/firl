package dev.firl.feature.meet

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Change
import dev.firl.domain.Messenger
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the meeting screen shows. */
data class MeetState(
    val myCode: String? = null,
    val theirCode: String = "",
    val busy: Boolean = false,
    val status: String? = null,
    val problem: String? = null,
)

/**
 * Meeting in person (dev build: codes shown as QR or pasted, ADR 0033).
 * Both phones take each other's code; whoever is second completes it, and
 * both then hear about the new contact.
 */
class MeetViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(MeetState())

    /** The screen's state. */
    val ui: StateFlow<MeetState> = state.asStateFlow()

    init {
        // A code lasts 2 minutes: a fresh one well before that.
        viewModelScope.launch {
            while (true) {
                newCode()
                delay(CODE_REFRESH_MS)
            }
        }
        viewModelScope.launch {
            messenger.changes.filterIsInstance<Change.ContactAdded>().collect { c ->
                state.update { it.copy(status = "Met ${c.contact.name}", problem = null) }
            }
        }
    }

    private suspend fun newCode() {
        try {
            val code = withContext(io) { messenger.meetCode() }
            state.update { it.copy(myCode = code) }
        } catch (e: Exception) {
            state.update { it.copy(problem = e.forPeople()) }
        }
    }

    /** The paste field changed. */
    fun theirCodeChanged(code: String) = state.update { it.copy(theirCode = code, problem = null) }

    /** A code was scanned (null: the person went back). */
    fun scanned(code: String?) {
        if (code == null) return
        theirCodeChanged(code)
        take()
    }

    /** Takes the code in the field. */
    fun take() {
        val code = state.value.theirCode.trim()
        if (code.isEmpty() || state.value.busy) return
        state.update { it.copy(busy = true, problem = null, status = null) }
        viewModelScope.launch {
            try {
                val met = messenger.meet(code)
                state.update {
                    it.copy(
                        busy = false,
                        theirCode = "",
                        status = if (met != null) "Met ${met.name}" else "Now let them take your code",
                    )
                }
            } catch (e: Exception) {
                state.update { it.copy(busy = false, problem = e.forPeople()) }
            }
        }
    }

    companion object {
        /** How often a new code is shown. */
        const val CODE_REFRESH_MS = 90_000L
    }
}
