package dev.firl.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Messenger
import dev.firl.domain.forPeople
import dev.firl.platform.Settings
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the You screen shows. */
data class YouState(
    /** What others call this phone's owner, until people have names. */
    val name: String = "",
    val met: Int = 0,
    /** Dev build: the relay typed at set-up. */
    val relay: String? = null,
    val problem: String? = null,
)

/** About this phone's owner; read again whenever anything changes. */
class YouViewModel(
    private val messenger: Messenger,
    private val settings: Settings,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(YouState())

    /** The screen's state. */
    val ui: StateFlow<YouState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            reload()
            messenger.changes.collect { reload() }
        }
    }

    /** Reads everything again (also when the screen comes back). */
    fun refresh() {
        viewModelScope.launch { reload() }
    }

    private suspend fun reload() {
        state.value = try {
            withContext(io) { YouState(messenger.me().firstName, messenger.contacts().size, settings.relayUrl) }
        } catch (e: Exception) {
            state.value.copy(problem = e.forPeople())
        }
    }
}
