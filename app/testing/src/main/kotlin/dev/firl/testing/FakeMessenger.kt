package dev.firl.testing

import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.FirlProblem
import dev.firl.domain.Message
import dev.firl.domain.Messenger
import dev.firl.domain.Note
import dev.firl.domain.Person
import dev.firl.domain.Unsent
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow

/** A phone in memory for view-model tests. Set [refuse] to make commands fail. */
class FakeMessenger : Messenger {
    val me = Person("aa", "me", true)
    val contacts = mutableListOf<Person>()
    val chats = mutableListOf<Chat>()
    val messages = mutableMapOf<String, MutableList<Message>>()
    var refuse: FirlProblem? = null
    var codes = 0
    /** What the codes look like. */
    var codeText: (Int) -> String = { "code-$it" }
    /** Codes that complete a meeting at once, and with whom. */
    val codesOf = mutableMapOf<String, Person>()
    /** Codes that say whose they are. */
    val ownerOf = mutableMapOf<String, Person>()
    val taken = mutableListOf<String>()
    /** The names chats were started with: what everyone in them gets. */
    val namesSent = mutableListOf<String>()
    /** If set, [meet] waits for it, like a slow network. */
    var meetWaits: CompletableDeferred<Unit>? = null

    private val flow = MutableSharedFlow<Change>(extraBufferCapacity = 64)
    override val changes: SharedFlow<Change> = flow

    /** Sends a change to whoever listens. */
    suspend fun emit(change: Change) = flow.emit(change)

    override fun me() = me
    override fun contacts() = contacts.toList()
    override fun renameContact(id: String, name: String): String {
        refuse?.let { throw it }
        val at = contacts.indexOfFirst { it.id == id }
        val kept = name.trim().ifEmpty { contacts[at].firstName }
        contacts[at] = contacts[at].copy(name = kept)
        return kept
    }

    override fun removeContact(id: String) {
        refuse?.let { throw it }
        if (!contacts.removeAll { it.id == id }) throw FirlProblem(FirlProblem.Kind.NOT_FOUND, id)
        chats.replaceAll { c ->
            if (c.members.any { it.id == id }) c.copy(members = c.members - me, active = false) else c
        }
    }

    override fun chats() = chats.sortedWith(compareByDescending<Chat> { it.lastAtSecs }.thenBy { it.name.lowercase() })
    override fun chat(chatId: String) = chats.firstOrNull { it.id == chatId }
    override fun messages(chatId: String): List<Message> =
        messages[chatId]?.toList() ?: throw FirlProblem(FirlProblem.Kind.NOT_FOUND, chatId)

    override suspend fun createChat(name: String, memberIds: List<String>): Chat {
        refuse?.let { throw it }
        namesSent += name
        val shown = name.ifBlank { contacts.filter { it.id in memberIds }.sortedBy { it.id }.joinToString { it.name } }
        val chat = Chat("c${chats.size + 1}", shown, listOf(me) + contacts.filter { it.id in memberIds }, true)
        chats += chat
        messages[chat.id] = mutableListOf()
        return chat
    }

    override suspend fun addMember(chatId: String, personId: String) {
        refuse?.let { throw it }
        val newcomer = contacts.first { it.id == personId }
        chats.replaceAll { if (it.id == chatId) it.copy(members = it.members + newcomer) else it }
    }

    override fun leaveChat(chatId: String) {
        refuse?.let { throw it }
        chats.replaceAll { if (it.id == chatId) it.copy(members = it.members - me, active = false) else it }
    }

    val notes = mutableMapOf<String, List<Note>>()
    override fun notes(chatId: String): List<Note> = notes[chatId].orEmpty()

    override fun markRead(chatId: String) {
        refuse?.let { throw it }
        chats.replaceAll { if (it.id == chatId) it.copy(unread = 0) else it }
    }

    /** How [send] keeps a message: sent at once by default. Set it to [Unsent.QUEUED] to keep it unsent. */
    var sendsAs: Unsent? = null

    override suspend fun send(chatId: String, text: String) {
        refuse?.let { throw it }
        val list = messages[chatId] ?: throw FirlProblem(FirlProblem.Kind.NOT_FOUND, chatId)
        val id = if (sendsAs == null) "m${list.size + 1}" else "unsent-${list.size + 1}"
        list += Message(id, me, 1_800_000_000L + list.size, text, unsent = sendsAs)
    }

    override fun discardUnsent(chatId: String, messageId: String) {
        refuse?.let { throw it }
        val list = messages[chatId] ?: throw FirlProblem(FirlProblem.Kind.NOT_FOUND, chatId)
        if (!list.removeAll { it.id == messageId && it.unsent != null }) throw FirlProblem(FirlProblem.Kind.NOT_FOUND, messageId)
    }

    override suspend fun catchUp() = Unit

    override fun meetCode(): String = codeText(++codes)

    override fun whoseCode(code: String): Person =
        ownerOf[code] ?: throw FirlProblem(FirlProblem.Kind.MEETING_FAILED, "not a meeting code")

    override suspend fun meet(code: String): Person? {
        refuse?.let { throw it }
        taken += code
        meetWaits?.await()
        return codesOf[code]?.also { contacts += it }
    }
}
