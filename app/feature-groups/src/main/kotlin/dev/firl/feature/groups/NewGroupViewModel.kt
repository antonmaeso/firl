package dev.firl.feature.groups

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the new-chat screen shows. */
data class NewGroupState(
    val contacts: List<Person> = emptyList(),
    val chosen: Set<String> = emptySet(),
    val name: String = "",
    val creating: Boolean = false,
    val createdId: String? = null,
    val problem: String? = null,
)

/**
 * Starts a chat with chosen contacts: one for a 1-to-1, more for a group.
 * Everyone must have met everyone; the core refuses otherwise (all-pairs).
 */
class NewGroupViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(NewGroupState())

    /** The screen's state. */
    val ui: StateFlow<NewGroupState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            val contacts = withContext(io) { messenger.contacts() }.sortedBy { it.name.lowercase() }
            state.update { it.copy(contacts = contacts) }
        }
    }

    /** Ticks or unticks a contact. */
    fun toggle(contactId: String) = state.update {
        it.copy(chosen = if (contactId in it.chosen) it.chosen - contactId else it.chosen + contactId, problem = null)
    }

    /** The name field changed. */
    fun nameChanged(name: String) = state.update { it.copy(name = name, problem = null) }

    /** Creates the chat; without a name it's named after the others. */
    fun create() {
        val s = state.value
        if (s.chosen.isEmpty() || s.creating) return
        val name = s.name.trim().ifEmpty {
            s.contacts.filter { it.id in s.chosen }.joinToString(", ") { it.name }
        }
        state.update { it.copy(creating = true, problem = null) }
        viewModelScope.launch {
            try {
                val chat = messenger.createChat(name, s.contacts.map { it.id }.filter { it in s.chosen })
                state.update { it.copy(creating = false, createdId = chat.id) }
            } catch (e: Exception) {
                state.update { it.copy(creating = false, problem = e.forPeople()) }
            }
        }
    }
}
