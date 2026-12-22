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

/**
 * The longest message the field takes, in UTF-16 units: never more
 * characters than the core's `MAX_MESSAGE_CHARS` (K63), which refuses longer.
 */
const val MAX_MESSAGE_LENGTH = 1_500

/** The most words in a message, as the core's `MAX_MESSAGE_WORDS` (the user, 2026-12-18). */
const val MAX_MESSAGE_WORDS = 150

/**
 * [text] cut to what the core takes: at most [MAX_MESSAGE_LENGTH] units, and
 * nothing from the word after the [MAX_MESSAGE_WORDS]th on.
 */
fun limitDraft(text: String): String {
    val short = text.take(MAX_MESSAGE_LENGTH)
    var words = 0
    for (i in short.indices) {
        val startsWord = !short[i].isWhitespace() && (i == 0 || short[i - 1].isWhitespace())
        if (startsWord && ++words > MAX_MESSAGE_WORDS) return short.substring(0, i)
    }
    return short
}

/** What one chat shows. */
data class ChatState(
    val chat: Chat? = null,
    val messages: List<Message> = emptyList(),
    val notes: List<Note> = emptyList(),
    val draft: String = "",
    val sending: Boolean = false,
    val problem: String? = null,
    /** The message whose details are open (one's own, tapped), by id. */
    val opened: String? = null,
    /** A waiting chat (ADR 0064) was made: this is the chat to show instead. */
    val madeId: String? = null,
    /** The owner gave up on this waiting chat. */
    val cancelled: Boolean = false,
) {
    /** The opened message as it is now, or null. */
    val openedMessage: Message? get() = opened?.let { id -> messages.firstOrNull { it.id == id } }
}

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
                    is Change.ContactAdded, is Change.MetAgain, is Change.ContactRemoved,
                    Change.MeetingChanged, is Change.MailChanged, Change.KeyNeeded -> false
                }
                if (mine) reload()
            }
        }
    }

    private suspend fun reload() {
        try {
            val chat = withContext(io) { messenger.chat(chatId) }
            if (chat == null) {
                // A waiting chat that was made meanwhile: move on to it.
                val made = withContext(io) { messenger.madeChat(chatId) }
                if (made != null) {
                    state.update { it.copy(madeId = made) }
                    return
                }
            }
            if (chat?.waiting != null) {
                state.update { it.copy(chat = chat, messages = emptyList(), notes = emptyList()) }
                return
            }
            val (messages, notes) = withContext(io) { messenger.messages(chatId) to messenger.notes(chatId) }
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

    /** Gives up on a chat that is waiting to be made (ADR 0064). */
    fun cancelWaiting() {
        viewModelScope.launch {
            try {
                withContext(io) { messenger.leaveChat(chatId) }
                state.update { it.copy(cancelled = true) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** The message field changed. It stops at [MAX_MESSAGE_WORDS] words or [MAX_MESSAGE_LENGTH] units. */
    fun draftChanged(text: String) = state.update { it.copy(draft = limitDraft(text), problem = null) }

    /** Shows who has one of one's own messages. */
    fun open(messageId: String) = state.update { s ->
        if (s.messages.any { it.id == messageId && it.author.isMe }) s.copy(opened = messageId) else s
    }

    /** Closes the message details. */
    fun close() = state.update { it.copy(opened = null) }

    /** Takes back an opened message that hasn't been sent yet. */
    fun discardOpened() {
        val id = state.value.opened ?: return
        viewModelScope.launch {
            try {
                withContext(io) { messenger.discardUnsent(chatId, id) }
                state.update { it.copy(opened = null) }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(opened = null, problem = e.forPeople()) }
                reload()
            }
        }
    }

    /**
     * Sends the draft. It's kept on this phone and goes in the background,
     * shown gold until another phone has it. It stays in the field if the
     * chat refuses it.
     */
    fun send() {
        val text = state.value.draft.trim()
        if (text.isEmpty() || state.value.sending) return
        state.update { it.copy(sending = true, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { messenger.send(chatId, text) }
                state.update { it.copy(sending = false, draft = "") }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(sending = false, problem = e.forPeople()) }
            }
        }
    }
}
