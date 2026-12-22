package dev.firl.feature.contacts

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
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Someone met, how many chats they share with this phone's owner now, and
 * whether they ask to have their mail held here (ADR 0043).
 */
data class Friend(val person: Person, val sharedChats: Int, val asksToHold: Boolean = false)

/** What the people screen shows. [friends] is null until read. */
data class PeopleState(val friends: List<Friend>? = null, val problem: String? = null)

/** Everyone met, by name; read again whenever anything changes. */
class PeopleViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(PeopleState())

    /** The screen's state. */
    val ui: StateFlow<PeopleState> = state.asStateFlow()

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
                val chats = messenger.chats().filter { it.active }
                val asks = messenger.mailRequests().map { it.id }.toSet()
                PeopleState(
                    messenger.contacts().sortedBy { it.name.lowercase() }.map { p ->
                        Friend(p, chats.count { c -> c.members.any { it.id == p.id } }, p.id in asks)
                    },
                )
            }
        } catch (e: Exception) {
            state.value.copy(problem = e.forPeople())
        }
    }
}
