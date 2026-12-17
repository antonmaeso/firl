package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.domain.RecoveryState
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the recovery friends screen shows. [words] is a secret: [toString] leaves it out. */
data class FriendsState(
    /** Everyone met, to choose from. */
    val contacts: List<Person> = emptyList(),
    /** The ids ticked. */
    val chosen: Set<String> = emptySet(),
    /** Friends chosen before (empty: none yet). */
    val current: List<Person> = emptyList(),
    /** Recovery words are set up: they must be typed, so they stay valid. */
    val needsWords: Boolean = false,
    val words: String = "",
    val saving: Boolean = false,
    /** Saved: the screen closes. */
    val saved: Boolean = false,
    val problem: String? = null,
    /** The fewest friends: [MIN_FRIENDS], or fewer set in a dev build (ADR 0066). */
    val fewest: Int = MIN_FRIENDS,
) {
    /** Can they be saved? At least [fewest], and the words if needed. */
    val canSave: Boolean
        get() = chosen.size >= fewest && !saving && (!needsWords || words.isNotBlank())

    override fun toString() =
        "FriendsState(${contacts.size} contacts, ${chosen.size} chosen, ${current.size} before, needsWords=$needsWords, " +
            "saving=$saving, saved=$saved)"

    companion object {
        /** The fewest friends (ADR 0063: the core refuses fewer). */
        const val MIN_FRIENDS = 3
    }
}

/**
 * Choosing the friends who vouch for this phone's owner if they lose it
 * (Three Amigos recovery, ADR 0063). A majority of them, at least 3, must
 * meet the new phone in person.
 */
class FriendsViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(FriendsState())

    /** The screen's state. */
    val ui: StateFlow<FriendsState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            try {
                val (contacts, current, recovery) = withContext(io) {
                    Triple(messenger.contacts(), messenger.recoveryFriends(), messenger.recovery())
                }
                state.update {
                    it.copy(
                        contacts = contacts.sortedBy { p -> p.name.lowercase() },
                        current = current,
                        chosen = current.map { p -> p.id }.toSet(),
                        needsWords = recovery.state is RecoveryState.SetUp,
                        fewest = messenger.devClock?.vouchesNeeded() ?: FriendsState.MIN_FRIENDS,
                    )
                }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** Ticks or unticks a contact. */
    fun toggle(id: String) = state.update {
        it.copy(chosen = if (id in it.chosen) it.chosen - id else it.chosen + id, problem = null)
    }

    /** The words field changed. */
    fun wordsChanged(text: String) = state.update { it.copy(words = text, problem = null) }

    /** Keeps the ticked friends: shared with every chat and contact. */
    fun save() {
        val s = state.value
        if (!s.canSave) return
        state.update { it.copy(saving = true, problem = null) }
        viewModelScope.launch {
            try {
                val words = s.words.trim().ifEmpty { null }.takeIf { s.needsWords }
                withContext(io) { messenger.chooseRecoveryFriends(s.chosen.toList(), words) }
                state.update { it.copy(saving = false, saved = true, words = "") }
            } catch (e: Exception) {
                state.update { it.copy(saving = false, problem = e.forPeople()) }
            }
        }
    }

    override fun onCleared() {
        state.update { it.copy(words = "") }
    }
}
