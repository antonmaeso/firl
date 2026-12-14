package dev.firl.feature.onboarding

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.PhoneSession
import dev.firl.domain.forPeople
import dev.firl.domain.relayProblem
import dev.firl.platform.Settings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** What the set-up screen shows. */
data class SetupState(
    val relayUrl: String = "",
    val opening: Boolean = false,
    val ready: Boolean = false,
    val problem: String? = null,
)

/**
 * Opens this phone through the relay the person chose, or the build's own
 * (dev: a public test relay). Asks only when there is neither, or when
 * opening failed.
 */
class SetupViewModel(private val session: PhoneSession, private val settings: Settings) : ViewModel() {
    private val state = MutableStateFlow(SetupState(relayUrl = settings.relayUrl?.ifEmpty { null } ?: session.defaultRelay.orEmpty()))

    /** The screen's state. */
    val ui: StateFlow<SetupState> = state.asStateFlow()

    init {
        if (state.value.relayUrl.isNotEmpty()) open()
    }

    /** The relay field changed. */
    fun relayChanged(url: String) = state.update { it.copy(relayUrl = url, problem = null) }

    /** Opens the phone with the relay in the field (blank: the build's own, if any). */
    fun open() {
        val chosen = state.value.relayUrl.trim().ifEmpty { null }
        val relay = chosen ?: session.defaultRelay
        relay?.let(::relayProblem)?.let { problem ->
            state.update { it.copy(problem = problem) }
            return
        }
        state.update { it.copy(opening = true, problem = null) }
        viewModelScope.launch {
            try {
                session.open(relay)
                // The build's own isn't kept: a later build may name another.
                settings.relayUrl = chosen.takeIf { it != session.defaultRelay }
                state.update { it.copy(opening = false, ready = true) }
            } catch (e: Exception) {
                state.update { it.copy(opening = false, problem = e.forPeople()) }
            }
        }
    }
}
