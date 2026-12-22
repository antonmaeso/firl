package dev.firl.feature.onboarding

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.PhoneSession
import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.domain.forPeople
import dev.firl.domain.relayProblem
import dev.firl.platform.Settings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Where to go once the phone is open. */
enum class AfterSetup {
    /** The chats: the usual. */
    CHATS,

    /** A new phone nobody knows yet: the welcome (name, recovery words). */
    WELCOME,

    /** A recovery the app forgot the words of: type them again. */
    RECOVER,
}

/** What the set-up screen shows. */
data class SetupState(
    val relayUrl: String = "",
    /** The person types a relay: the build has none, or they asked to after a failure. Never just because firl starts. */
    val asksRelay: Boolean = false,
    val opening: Boolean = false,
    val ready: Boolean = false,
    /** Once [ready]: where to go. */
    val next: AfterSetup = AfterSetup.CHATS,
    val problem: String? = null,
) {
    /** firl is opening, or about to show the next screen: nothing to ask. */
    val starting: Boolean get() = opening || ready
}

/**
 * Where a phone opened just now goes: the welcome until it was done or
 * skipped (and only while nobody knows this phone: an older install with
 * friends skips it), the recover screen if a recovery needs its words again.
 */
fun afterSetup(recovery: RecoveryStatus, welcomed: Boolean): AfterSetup {
    val state = recovery.state
    return when {
        state is RecoveryState.Recovering && state.needsWords -> AfterSetup.RECOVER
        state is RecoveryState.Recovering -> AfterSetup.CHATS
        !welcomed && recovery.canRecover -> AfterSetup.WELCOME
        else -> AfterSetup.CHATS
    }
}

/**
 * Opens this phone through the relay the person chose, or the build's own
 * (dev: a public test relay). Asks only when there is neither; if
 * opening fails the person can try again or type another relay. Then says where to go ([AfterSetup]).
 */
class SetupViewModel(private val session: PhoneSession, private val settings: Settings) : ViewModel() {
    private val state = MutableStateFlow(SetupState(relayUrl = session.relayFor(settings.relayUrl).orEmpty()))

    /** The screen's state. */
    val ui: StateFlow<SetupState> = state.asStateFlow()

    init {
        if (state.value.relayUrl.isNotEmpty()) open() else state.update { it.copy(asksRelay = true) }
    }

    /** The relay field changed. */
    fun relayChanged(url: String) = state.update { it.copy(relayUrl = url, problem = null) }

    /** Opening failed, and the person wants to type another relay. */
    fun changeRelay() = state.update { it.copy(asksRelay = true) }

    /** Opens the phone with the relay in the field (blank: the build's own, if any). */
    fun open() {
        val chosen = state.value.relayUrl.trim().ifEmpty { null }
        val relay = session.relayFor(chosen)
        relay?.let(::relayProblem)?.let { problem ->
            state.update { it.copy(asksRelay = true, problem = problem) }
            return
        }
        state.update { it.copy(opening = true, problem = null) }
        viewModelScope.launch {
            try {
                val phone = session.open(relay)
                // The build's own isn't kept: a later build may name another.
                settings.relayUrl = chosen.takeIf { it != session.defaultRelay }
                val next = afterSetup(phone.recovery(), settings.welcomed)
                state.update { it.copy(opening = false, ready = true, next = next) }
            } catch (e: Exception) {
                state.update { it.copy(opening = false, problem = e.forPeople()) }
            }
        }
    }
}
