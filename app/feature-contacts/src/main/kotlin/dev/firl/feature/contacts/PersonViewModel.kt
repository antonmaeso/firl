package dev.firl.feature.contacts

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Chat
import dev.firl.domain.MailWith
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

/** What a contact's screen shows. */
data class PersonState(
    val person: Person? = null,
    /** The chats both are in: removing them leaves these. */
    val shared: List<Chat> = emptyList(),
    /** Asking "really?" before removing. */
    val asking: Boolean = false,
    val removing: Boolean = false,
    /** The name field while it's being changed. */
    val naming: String? = null,
    /**
     * Choosing whose new phone this is (Three Amigos, ADR 0063): the other
     * contacts; null when not choosing.
     */
    val vouching: List<Person>? = null,
    /** Vouched: the name of the contact whose new phone this is. */
    val vouchedFor: String? = null,
    /** Holding mail, both ways (ADR 0043). */
    val mail: MailWith = MailWith(),
    /** Showing what holding their mail means, to accept or decline. */
    val answeringMail: Boolean = false,
    /** Not a contact (any more), whichever side ended it: leave the screen. */
    val gone: Boolean = false,
    val problem: String? = null,
)

/** One contact, and removing them. Nothing is removed before [remove]. */
class PersonViewModel(
    private val messenger: Messenger,
    private val personId: String,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(PersonState())

    /** The screen's state. */
    val ui: StateFlow<PersonState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            reload()
            messenger.changes.collect { reload() }
        }
    }

    private suspend fun reload() {
        try {
            val (person, shared) = withContext(io) {
                messenger.contacts().find { it.id == personId } to
                    messenger.chats().filter { c -> c.active && c.members.any { it.id == personId } }
            }
            val mail = if (person == null) MailWith() else withContext(io) { messenger.mailWith(personId) }
            // A removed contact's name stays while the screen closes.
            state.update {
                it.copy(
                    person = person ?: it.person,
                    shared = shared,
                    mail = mail,
                    // They took the question back: there is nothing to answer.
                    answeringMail = it.answeringMail && mail.asksMe,
                    gone = person == null,
                )
            }
        } catch (e: Exception) {
            state.update { it.copy(problem = e.forPeople()) }
        }
    }

    /** Opens the name field: empty means the name from their key. */
    fun editName() = state.update { s ->
        s.copy(naming = s.person?.let { if (it.name == it.firstName) "" else it.name }, problem = null)
    }

    /** The name field changed. */
    fun nameChanged(text: String) = state.update { it.copy(naming = text) }

    /** Leaves the name as it is. */
    fun keepName() = state.update { it.copy(naming = null) }

    /** Keeps the typed name, on this phone only. */
    fun saveName() {
        val name = state.value.naming ?: return
        keepName()
        viewModelScope.launch {
            try {
                withContext(io) { messenger.renameContact(personId, name) }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** "Vouch: this is the new phone of…": shows the other contacts to choose from. */
    fun askVouch() {
        viewModelScope.launch {
            try {
                val others = withContext(io) { messenger.contacts().filter { it.id != personId } }
                state.update { it.copy(vouching = others.sortedBy { p -> p.name.lowercase() }, problem = null) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** Not vouching after all. */
    fun keepVouch() = state.update { it.copy(vouching = null) }

    /**
     * This contact is the new phone of [lost], who lost theirs: vouch. The
     * core refuses unless [lost] chose this phone's owner as a recovery friend.
     */
    fun vouchFor(lost: Person) {
        state.update { it.copy(vouching = null, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { messenger.vouchFor(personId, lost.id) }
                state.update { it.copy(vouchedFor = lost.name) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** Asks them to hold this phone's mail while it's off (ADR 0043). */
    fun askToHold() = changeMail { messenger.askToHold(personId) }

    /** Stops asking them, or has them stop holding this phone's mail. */
    fun stopAsking() = changeMail { messenger.stopAsking(personId) }

    /** Shows what holding their mail means. Nothing is held before [answerMail]. */
    fun readMailRequest() = state.update { it.copy(answeringMail = it.mail.asksMe, problem = null) }

    /** Decides later: the question stays. */
    fun answerMailLater() = state.update { it.copy(answeringMail = false) }

    /** The owner's answer, given in the dialog of [readMailRequest]. */
    fun answerMail(yes: Boolean) {
        if (!state.value.answeringMail) return
        answerMailLater()
        changeMail { messenger.answerHold(personId, yes) }
    }

    /** Stops holding their mail. */
    fun stopHolding() = changeMail { messenger.stopHolding(personId) }

    private fun changeMail(change: () -> Unit) {
        state.update { it.copy(problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { change() }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** Shows what removing them means, to confirm or not. */
    fun ask() = state.update { it.copy(asking = true, problem = null) }

    /** Changed their mind. */
    fun keep() = state.update { it.copy(asking = false) }

    /** Removes them, once [ask] was answered. */
    fun remove() {
        if (!state.value.asking || state.value.removing) return
        state.update { it.copy(asking = false, removing = true) }
        viewModelScope.launch {
            try {
                withContext(io) { messenger.removeContact(personId) }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
            state.update { it.copy(removing = false) }
        }
    }
}
