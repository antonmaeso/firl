package dev.firl.feature.onboarding

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.PhoneSession
import dev.firl.domain.forPeople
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
 * Opens this phone through the relay the person typed (their Raspberry Pi).
 * Once set up, the next start opens it straight away.
 */
class SetupViewModel(private val session: PhoneSession, private val settings: Settings) : ViewModel() {
    private val state = MutableStateFlow(SetupState(relayUrl = settings.relayUrl.orEmpty()))

    /** The screen's state. */
    val ui: StateFlow<SetupState> = state.asStateFlow()

    init {
        if (settings.relayUrl != null) open()
    }

    /** The relay field changed. */
    fun relayChanged(url: String) = state.update { it.copy(relayUrl = url, problem = null) }

    /** Opens the phone with the relay in the field (blank: none). */
    fun open() {
        val relay = state.value.relayUrl.trim().ifEmpty { null }
        if (relay != null && !relay.startsWith("http://") && !relay.startsWith("https://")) {
            state.update { it.copy(problem = "The relay starts with http:// or https://") }
            return
        }
        state.update { it.copy(opening = true, problem = null) }
        viewModelScope.launch {
            try {
                session.open(relay)
                settings.relayUrl = relay.orEmpty()
                state.update { it.copy(opening = false, ready = true) }
            } catch (e: Exception) {
                state.update { it.copy(opening = false, problem = e.forPeople()) }
            }
        }
    }
}
