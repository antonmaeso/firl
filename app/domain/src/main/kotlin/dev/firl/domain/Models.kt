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
    /** Set while the chat isn't made yet: the others' phones haven't answered (ADR 0064). */
    val waiting: ChatWaiting? = null,
)

/**
 * A chat waiting to be made (ADR 0064): it is tried again by itself, also
 * while the app is closed, until a member's phone answers.
 */
data class ChatWaiting(
    val sinceSecs: Long,
    /** Why it can't be made after all (e.g. two of them never met); null while still trying. */
    val problem: String? = null,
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
) {
    /** 🔒 Leaves out [text]: what people write never goes into a log (K60). */
    override fun toString() = "Message($id, by=${author.id}, at=$sentAtSecs, delivery=$delivery, unsent=$unsent)"
}

/**
 * How far a message got: [reached] of the [members] others' phones have it;
 * [have] are those, [waiting] the rest. It doesn't say who read it.
 */
data class Delivery(
    val reached: Int,
    val members: Int,
    val have: List<Person> = emptyList(),
    val waiting: List<Person> = emptyList(),
    /** Those of [waiting] for whom a friend's phone keeps it until they're back (ADR 0043). */
    val withFriend: List<Person> = emptyList(),
)

/** What a contact said when asked to hold this phone's mail (ADR 0043). */
enum class MailHelp {
    /** Not asked. */
    NOT_ASKED,

    /** Asked; they haven't answered. */
    ASKED,

    /** They hold it: friends can leave messages with them while this phone is away. */
    YES,

    /** They said no. */
    NO,

    /** They, or this phone's owner, stopped it. */
    STOPPED,
}

/** Holding mail between this phone and one contact, both ways (ADR 0043). */
data class MailWith(
    /** Do they hold this phone's mail? */
    val they: MailHelp = MailHelp.NOT_ASKED,
    /** They ask this phone to hold theirs, and its owner hasn't answered. */
    val asksMe: Boolean = false,
    /** This phone holds theirs. */
    val iHold: Boolean = false,
)

/** What this phone's owner allows when it comes to friends' mail (ADR 0043). */
data class MailSettings(
    /** May this phone hold and pass on friends' mail at all? */
    val on: Boolean = true,
    /** Most mail held for all friends together, in MB. */
    val totalMb: Int = 5,
    /** The largest message held, in KB. */
    val largestKb: Int = 16,
) {
    companion object {
        /** The totals offered, in MB (the core takes 1 to 50). */
        val TOTALS_MB = listOf(1, 5, 10, 25, 50)

        /** The largest messages offered, in KB (the core takes only these). */
        val LARGEST_KB = listOf(1, 4, 16)
    }
}

/**
 * **Dev builds only:** how friend mailboxes are used on this phone, in lines
 * to read. People, sizes and times; never text.
 */
data class MailReport(
    /** What this phone holds, one line per friend. */
    val held: List<String> = emptyList(),
    /** What waits for people who are away, one line per person. */
    val left: List<String> = emptyList(),
    /** Friends' letters waiting here to be passed on. */
    val toPass: Int = 0,
    /** The last steps since the app started, newest first. */
    val steps: List<Step> = emptyList(),
) {
    /** What happened, and when. */
    data class Step(val atSecs: Long, val what: String)
}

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

/** One emoji of a meeting by touch, with its name to say aloud. */
data class Emoji(val symbol: String, val name: String)

/** How far a meeting by touch is (ADR 0045). */
enum class MeetingState {
    /** Both screens show the emoji: compare, then confirm or say "not them". */
    COMPARING,

    /** Confirmed here; the other person hasn't yet. */
    WAITING_FOR_THEM,

    /** Both confirmed: a contact. */
    MET,

    /** One of them said it isn't them. */
    CANCELLED,

    /** Nobody confirmed in time. */
    EXPIRED,
}

/**
 * A meeting by touch after the handshake: who, and the [emoji] both screens
 * must show. [id] changes with every touch. Never log the emoji.
 */
data class Meeting(
    val id: Long,
    val person: Person,
    val emoji: List<Emoji>,
    val state: MeetingState,
    /** The photo they sent with their name (ADR 0065); null if none. */
    val photo: Photo? = null,
) {
    override fun toString() = "Meeting($id, $state)"
}

/** The owner's own name and photo, as the app keeps them; sent at meetings (ADR 0065). */
data class OwnProfile(val name: String? = null, val photo: Photo? = null)

/**
 * A person's photo (ADR 0065): a square JPEG of at most [MAX_BYTES], as it
 * travels at a meeting. Two are equal when their bytes are.
 */
class Photo(val jpeg: ByteArray) {
    override fun equals(other: Any?) = other is Photo && other.jpeg.contentEquals(jpeg)

    override fun hashCode() = jpeg.contentHashCode()

    override fun toString() = "Photo(${jpeg.size} bytes)"

    companion object {
        /** The largest photo a meeting carries (the core's `MAX_PHOTO`). */
        const val MAX_BYTES = 32 * 1024

        /** The side, in pixels, of the square photo the app makes. */
        const val SIDE = 256
    }
}

/** Where this phone is with recovery (ADR 0008, ADR 0047). */
sealed interface RecoveryState {
    /** No recovery words yet: losing this phone loses its identity. */
    data object NotSetUp : RecoveryState

    /** Words were made at [sinceSecs]. They can't be shown again: they aren't kept. */
    data class SetUp(val sinceSecs: Long) : RecoveryState

    /**
     * Recovering an old identity since [sinceSecs]: friends' phones are
     * finding this one. [needsWords]: the app restarted before any of them
     * answered, so the words must be typed again.
     */
    data class Recovering(val sinceSecs: Long, val needsWords: Boolean) : RecoveryState
}

/**
 * Recovery on this phone. [canRecover]: nobody knows this phone yet, so it
 * could still recover an old identity. [hasDirectory]: friends who moved can
 * be found, and a recovery here can be found.
 */
data class RecoveryStatus(val state: RecoveryState, val canRecover: Boolean, val hasDirectory: Boolean = true)

/**
 * The 24 recovery words, made once. A secret: show them only on a screen
 * no screenshot can take, never log or save them. [toString] leaves them out.
 */
class RecoveryWords(val words: List<String>) {
    override fun toString() = "RecoveryWords(${words.size} words)"
}

/**
 * How far typed recovery words are: [count] words, [unknown] the ones (from
 * 1) that aren't recovery words, [valid] when all 24 add up. Holds no word.
 */
data class WordsCheck(val count: Int, val unknown: List<Int>, val valid: Boolean)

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

    /** The meeting by touch changed (emoji to show, or they confirmed or cancelled): read it again. */
    data object MeetingChanged : Change

    /** An enrolment asks this phone for its friend key: the key making starts (ADR 0069). */
    data object KeyNeeded : Change

    /** Someone asked, answered or stopped holding mail (ADR 0043), here or there. */
    data class MailChanged(val contact: Person) : Change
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

        /** Recovery couldn't be set up or begun (e.g. a typo in the words, or this phone isn't new). */
        RECOVERY_FAILED,

        /** The person must unlock the phone first, then try again (ADR 0069). */
        UNLOCK_NEEDED,

        /** Anything else. */
        FAILED,
    }
}

/** Where this phone's identity key lives, as its key attestation shows (ADR 0060). */
enum class KeyPlace {
    /** A separate security chip. */
    STRONGBOX,

    /** The phone's secure area (Trusted Execution Environment). */
    SECURE_AREA,

    /** Not shown by a passing attestation. */
    UNPROVEN,

    /** A dev build's software key. */
    SOFTWARE,
}

/**
 * How well this phone's identity key is protected: does its attestation pass
 * the check other phones make at a meeting? [problem] is English, for
 * developers and testers.
 */
data class KeyProtection(val place: KeyPlace, val attested: Boolean, val problem: String? = null) {
    /** One line for the settings screen. */
    fun forPeople(): String = when {
        place == KeyPlace.SOFTWARE -> "Software key (dev build)"
        attested && place == KeyPlace.STRONGBOX -> "In a separate security chip (StrongBox), checked"
        attested -> "In the phone's secure area (TEE), checked"
        else -> "Not checked: ${problem ?: "unknown"}"
    }
}

/**
 * Three Amigos recovery on a new phone (ADR 0063): a friend of the lost
 * phone met this one and said whose it is. [friends] not met yet have no
 * name here; [vouchers] and [signed] are ids.
 */
data class LostPhone(
    val lost: Person,
    val friends: List<Person>,
    /** How many of [friends] must vouch. */
    val needed: Int,
    /** Those chosen to vouch. */
    val vouchers: List<String>,
    /** Those who vouched. */
    val signed: List<String>,
    /** All vouched: contacts follow this phone after 48 hours. */
    val done: Boolean,
)

/**
 * A move from this phone's key that its friends signed, waiting, which the
 * owner hasn't decided on (K153, ADR 0063 part 7). [takesEffectAt] is unix
 * seconds.
 */
data class MovePending(
    val newPhone: Person,
    val friends: List<Person>,
    val takesEffectAt: Long,
)
