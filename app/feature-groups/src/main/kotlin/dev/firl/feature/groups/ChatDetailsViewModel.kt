package dev.firl.feature.groups

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Chat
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

/** What a chat's details show. */
data class ChatDetailsState(
    val chat: Chat? = null,
    /** Contacts who aren't in the chat. Whether they met everyone is asked when adding. */
    val others: List<Person> = emptyList(),
    val choosing: Boolean = false,
    /** Who is being added now. */
    val adding: Person? = null,
    /** Asking "really?" before leaving. */
    val asking: Boolean = false,
    val problem: String? = null,
)

/** One chat's members: adding someone, and leaving. */
class ChatDetailsViewModel(
    private val messenger: Messenger,
    private val chatId: String,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(ChatDetailsState())

    /** The screen's state. */
    val ui: StateFlow<ChatDetailsState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            reload()
            messenger.changes.collect { reload() }
        }
    }

    private suspend fun reload() {
        try {
            val (chat, contacts) = withContext(io) { messenger.chat(chatId) to messenger.contacts() }
            val inside = chat?.members.orEmpty().map { it.id }.toSet()
            val others = contacts.filterNot { it.id in inside }.sortedBy { it.name.lowercase() }
            state.update { it.copy(chat = chat, others = others) }
        } catch (e: Exception) {
            state.update { it.copy(problem = e.forPeople()) }
        }
    }

    /** Shows or hides the people to add. */
    fun choose(open: Boolean) = state.update { it.copy(choosing = open, problem = null) }

    /** Adds [person]; the core refuses if someone here hasn't met them. */
    fun add(person: Person) {
        if (state.value.adding != null) return
        state.update { it.copy(choosing = false, adding = person, problem = null) }
        viewModelScope.launch {
            try {
                messenger.addMember(chatId, person.id)
                reload()
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
            state.update { it.copy(adding = null) }
        }
    }

    /** Asks before leaving, or stops asking. */
    fun askToLeave(asking: Boolean) = state.update { it.copy(asking = asking, problem = null) }

    /** Leaves, once asked. */
    fun leave() {
        if (!state.value.asking) return
        state.update { it.copy(asking = false) }
        viewModelScope.launch {
            try {
                withContext(io) { messenger.leaveChat(chatId) }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }
}
