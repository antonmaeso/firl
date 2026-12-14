package dev.firl.feature.chat

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.Message
import dev.firl.domain.Messenger
import dev.firl.domain.Note
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What one chat shows. */
data class ChatState(
    val chat: Chat? = null,
    val messages: List<Message> = emptyList(),
    val notes: List<Note> = emptyList(),
    val draft: String = "",
    val sending: Boolean = false,
    val problem: String? = null,
)

/** One chat: its messages, and sending. */
class ChatViewModel(
    private val messenger: Messenger,
    private val chatId: String,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(ChatState())

    /** Is the chat on the screen, with the phone awake? */
    private var seen = false

    /** The screen's state. */
    val ui: StateFlow<ChatState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            reload()
            messenger.changes.collect { change ->
                val mine = when (change) {
                    is Change.ChatChanged -> change.chatId == chatId
                    is Change.MessageReceived -> change.chatId == chatId
                    is Change.ChatAdded -> change.chat.id == chatId
                    is Change.ContactRenamed -> true // names in the title and the messages
                    is Change.ContactAdded, is Change.MetAgain, is Change.ContactRemoved -> false
                }
                if (mine) reload()
            }
        }
    }

    private suspend fun reload() {
        try {
            val (chat, messages, notes) = withContext(io) {
                Triple(messenger.chat(chatId), messenger.messages(chatId), messenger.notes(chatId))
            }
            state.update { it.copy(chat = chat, messages = messages, notes = notes) }
            if (seen) withContext(io) { messenger.markRead(chatId) }
        } catch (e: Exception) {
            state.update { it.copy(problem = e.forPeople()) }
        }
    }

    /** The chat came on the screen or left it. Only what is seen counts as read. */
    fun shown(seen: Boolean) {
        this.seen = seen
        if (seen) viewModelScope.launch { reload() }
    }

    /** The message field changed. */
    fun draftChanged(text: String) = state.update { it.copy(draft = text, problem = null) }

    /** Sends the draft. It stays in the field if sending fails. */
    fun send() {
        val text = state.value.draft.trim()
        if (text.isEmpty() || state.value.sending) return
        state.update { it.copy(sending = true, problem = null) }
        viewModelScope.launch {
            try {
                messenger.send(chatId, text)
                state.update { it.copy(sending = false, draft = "") }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(sending = false, problem = e.forPeople()) }
            }
        }
    }
}
