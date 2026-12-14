package dev.firl.domain

/** A person: this phone's owner, or someone met in person. */
data class Person(val id: String, val name: String, val isMe: Boolean) {
    /** Their name before anyone renames them: the start of their key, the same on every phone. */
    val firstName get() = "contact-${id.drop(2).take(8)}"
}

/** A chat of two or more people. Read-only once this phone's owner left it. */
data class Chat(
    val id: String,
    val name: String,
    val members: List<Person>,
    val active: Boolean,
    /** The last message. */
    val last: Message? = null,
    /** How many of the others' messages haven't been read on this phone. */
    val unread: Int = 0,
    /** When the last message was sent or, without one, when something last happened here. */
    val lastAtSecs: Long = 0,
)

/** A message. [text] is null while this phone has no key for it yet. */
data class Message(
    val id: String,
    val author: Person,
    val sentAtSecs: Long,
    val text: String?,
    /** For one's own messages: whose phones have it. */
    val delivery: Delivery? = null,
    /** For one's own messages not sent yet: why. */
    val unsent: Unsent? = null,
)

/**
 * How far a message got: [reached] of the [members] others' phones have it;
 * [have] are those, [waiting] the rest. It doesn't say who read it.
 */
data class Delivery(
    val reached: Int,
    val members: Int,
    val have: List<Person> = emptyList(),
    val waiting: List<Person> = emptyList(),
)

/** Why one of this phone's messages hasn't been sent yet. */
enum class Unsent {
    /** Kept on this phone; it goes once the chat is caught up with, also after a restart. */
    QUEUED,

    /** The chat refused it (e.g. you were removed). It stays until removed. */
    REFUSED,
}

/**
 * Something that happened in a chat, shown between its messages: after the
 * first [place] of them.
 */
data class Note(val id: String, val by: Person, val atSecs: Long, val what: What, val place: Int) {
    /** What happened. */
    sealed interface What {
        /** [by] started the chat. */
        data object Started : What

        /** [by] added [person]. */
        data class Added(val person: Person) : What

        /** [person] left. */
        data class Left(val person: Person) : What
    }
}

/** Something changed in the core. */
sealed interface Change {
    /** Met someone (also when they completed the meeting). */
    data class ContactAdded(val contact: Person) : Change

    /** Met someone who already was a contact. */
    data class MetAgain(val contact: Person) : Change

    /** A contact got another name on this phone. */
    data class ContactRenamed(val contact: Person) : Change

    /** A contact was removed, by this phone's owner or by them. */
    data class ContactRemoved(val contact: Person) : Change

    /** Added to a chat, or started one. */
    data class ChatAdded(val chat: Chat) : Change

    /** A chat's messages or members changed: read it again. */
    data class ChatChanged(val chatId: String) : Change

    /** Someone else's message arrived. */
    data class MessageReceived(val chatId: String, val message: Message, val chatName: String = "") : Change
}

/** Why a command didn't work. [reason] is for developers, not users. */
class FirlProblem(val kind: Kind, val reason: String) : Exception("$kind: $reason") {
    /** What went wrong. */
    enum class Kind {
        /** The phone couldn't be opened. */
        CANNOT_START,

        /** No such chat or contact. */
        NOT_FOUND,

        /** The rules don't allow it (e.g. not everyone has met everyone). */
        NOT_ALLOWED,

        /** Someone's phone is needed and didn't answer; the reason says whose. */
        OUT_OF_REACH,

        /** The meeting code was wrong, too old or already used. */
        MEETING_FAILED,

        /** Still catching up on this chat: try again in a moment. */
        CATCHING_UP,

        /** Anything else. */
        FAILED,
    }
}
