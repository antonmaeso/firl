package dev.firl.feature.meet

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Change
import dev.firl.domain.Messenger
import dev.firl.domain.Person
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
    /** Taken theirs, waiting for them: about how long they still have. */
    val secondsLeft: Int? = null,
    val problem: String? = null,
)

/**
 * Meeting in person (dev build: codes shown as QR or pasted, ADR 0033).
 * Both phones take each other's code; whoever is second completes it, and
 * both then hear about the new contact.
 *
 * The core holds one meeting at a time: a new code cancels a half-finished
 * one. So once this phone took theirs, its own code stays until it expires.
 */
class MeetViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(MeetState())

    /** The screen's state. */
    val ui: StateFlow<MeetState> = state.asStateFlow()

    /** How long ago the code on the screen was made. */
    private var codeAge = 0L

    /** The meeting under way was finished from their side. */
    private var theyFinishedIt = false

    init {
        viewModelScope.launch {
            newCode()
            while (true) {
                delay(TICK_MS)
                codeAge += TICK_MS
                refreshOrCountDown()
            }
        }
        viewModelScope.launch {
            messenger.changes.filterIsInstance<Change.ContactAdded>().collect { c ->
                val waiting = state.value.busy || state.value.secondsLeft != null
                met(c.contact)
                if (waiting) {
                    theyFinishedIt = true
                    newCode() // the meeting used this one up
                }
            }
        }
    }

    private fun secondsLeft() = ((CODE_KEPT_MS - codeAge) / 1000).toInt()

    private suspend fun refreshOrCountDown() {
        val now = state.value
        when {
            // Their code is on its way: a new one here would cancel that.
            now.busy -> {}
            now.secondsLeft == null -> if (codeAge >= CODE_REFRESH_MS) newCode()
            codeAge < CODE_KEPT_MS -> state.update { it.copy(secondsLeft = secondsLeft()) }
            else -> {
                state.update {
                    it.copy(status = null, secondsLeft = null, problem = "Time ran out: take each other's code again")
                }
                newCode()
            }
        }
    }

    private fun met(person: Person) =
        state.update { it.copy(status = "Met ${person.name}", secondsLeft = null, problem = null) }

    private suspend fun newCode() {
        try {
            val code = withContext(io) { messenger.meetCode() }
            codeAge = 0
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
        state.update { it.copy(busy = true, problem = null, status = null, secondsLeft = null) }
        theyFinishedIt = false
        viewModelScope.launch {
            try {
                val person = messenger.meet(code)
                state.update { it.copy(busy = false, theirCode = "") }
                when {
                    theyFinishedIt -> {} // both took at once: already told
                    person != null -> {
                        met(person)
                        newCode()
                    }
                    else -> state.update {
                        it.copy(status = "Now let them take your code", secondsLeft = secondsLeft())
                    }
                }
            } catch (e: Exception) {
                state.update { it.copy(busy = false, problem = e.forPeople()) }
            }
        }
    }

    companion object {
        /** How often a new code is shown: well before the old one expires, at 2 minutes. */
        const val CODE_REFRESH_MS = 90_000L

        /** How long a code stays when the other person still has to take it. */
        const val CODE_KEPT_MS = 110_000L

        /** Not every second: screen readers would announce each change. */
        const val TICK_MS = 10_000L
    }
}
