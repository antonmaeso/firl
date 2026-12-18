package dev.firl.feature.chat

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
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the chats list shows. */
data class ChatsState(
    val me: Person? = null,
    /** What "You are …" says: the welcome's name, else the core's. Null before the phone was read. */
    val name: String? = null,
    val chats: List<Chat> = emptyList(),
    val contacts: Int = 0,
    val problem: String? = null,
    /** This phone's clock seems this many minutes behind (K120): others' messages wait. */
    val clockBehindMinutes: Long? = null,
)

/** The chats list, read again whenever anything changes. [ownName]: the welcome's name (`Settings.ownName`). */
class ChatsViewModel(
    private val messenger: Messenger,
    private val ownName: () -> String? = { null },
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(ChatsState())

    /** The screen's state. */
    val ui: StateFlow<ChatsState> = state.asStateFlow()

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
            withContext(io) {
                val me = messenger.me()
                ChatsState(
                    me = me,
                    name = ownName() ?: me.name,
                    chats = messenger.chats(),
                    contacts = messenger.contacts().size,
                    clockBehindMinutes = messenger.clockBehindSecs()?.let { (it + 59) / 60 },
                )
            }
        } catch (e: Exception) {
            state.value.copy(problem = e.forPeople())
        }
    }
}
