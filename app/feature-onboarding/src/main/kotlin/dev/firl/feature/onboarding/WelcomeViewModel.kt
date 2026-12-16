package dev.firl.feature.onboarding

import androidx.lifecycle.ViewModel
import dev.firl.platform.Settings
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/** The welcome's two steps. */
enum class WelcomeStep {
    /** Your name (photo comes later, K143). */
    NAME,

    /** Why recovery words matter: show them now, or later. */
    WORDS,
}

/** What the welcome shows. */
data class WelcomeState(
    val step: WelcomeStep = WelcomeStep.NAME,
    val name: String = "",
    /** Skipped the words: go to the chats. */
    val done: Boolean = false,
)

/**
 * The welcome on a new phone (roadmap 3.2, screen 1): a name, kept on this
 * phone only, then recovery words, now or later. Showing the words and
 * recovering are other screens (`:feature-recovery`); whoever ends the
 * welcome sets [Settings.welcomed].
 */
class WelcomeViewModel(private val settings: Settings) : ViewModel() {
    private val state = MutableStateFlow(WelcomeState(name = settings.ownName.orEmpty()))

    /** The screen's state. */
    val ui: StateFlow<WelcomeState> = state.asStateFlow()

    /** The name field changed. */
    fun nameChanged(text: String) = state.update { it.copy(name = text.take(MAX_NAME)) }

    /** Keeps the name (blank: none) and goes on to the recovery words. */
    fun next() {
        settings.ownName = state.value.name.trim().ifEmpty { null }
        state.update { it.copy(step = WelcomeStep.WORDS) }
    }

    /** No name: on to the recovery words. */
    fun skipName() = state.update { it.copy(step = WelcomeStep.WORDS) }

    /** Back to the name. */
    fun back() = state.update { it.copy(step = WelcomeStep.NAME) }

    /** Words later (from the You tab): the welcome is over. */
    fun later() {
        settings.welcomed = true
        state.update { it.copy(done = true) }
    }

    private companion object {
        /** As long as the core keeps names (`firl_node::MAX_NAME_CHARS`). */
        const val MAX_NAME = 40
    }
}
