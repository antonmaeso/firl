package dev.firl.feature.chat

import dev.firl.designsystem.BubbleTone
import dev.firl.designsystem.dayOf
import dev.firl.domain.Chat
import dev.firl.domain.Message
import dev.firl.domain.Note
import dev.firl.domain.Unsent
import java.time.ZonedDateTime

/** What a chat shows, from top to bottom. */
internal sealed interface ChatItem {
    /** Unique in its chat, and the same after more messages came. */
    val key: String

    /** A new day starts. */
    data class Day(val name: String, override val key: String) : ChatItem

    /** A message. */
    data class Line(val message: Message) : ChatItem {
        override val key get() = message.id
    }

    /** Someone started the chat, came or left. */
    data class Happened(val note: Note) : ChatItem {
        override val key get() = note.id
    }
}

/**
 * [messages] with the [notes] between them, and a heading wherever the day
 * changes. They stay in the order every phone shows, even where someone's
 * clock was wrong.
 */
internal fun chatItems(
    messages: List<Message>,
    notes: List<Note> = emptyList(),
    now: ZonedDateTime = ZonedDateTime.now(),
): List<ChatItem> = buildList {
    var day: String? = null
    fun put(item: ChatItem, atSecs: Long) {
        val its = dayOf(atSecs, now)
        if (its != day) add(ChatItem.Day(its, "day-${item.key}"))
        day = its
        add(item)
    }
    val waiting = ArrayDeque(notes)
    messages.forEachIndexed { i, m ->
        while (waiting.isNotEmpty() && waiting.first().place <= i) waiting.removeFirst().let { put(ChatItem.Happened(it), it.atSecs) }
        put(ChatItem.Line(m), m.sentAtSecs)
    }
    waiting.forEach { put(ChatItem.Happened(it), it.atSecs) }
}

/** A note in words. */
internal fun inWords(note: Note): String {
    val by = if (note.by.isMe) "You" else note.by.name
    return when (val what = note.what) {
        Note.What.Started -> "$by started this chat"
        is Note.What.Added ->
            if (what.person.isMe) {
                "$by added you. Earlier messages stay locked"
            } else {
                "$by added ${what.person.name}, who can read from here on, not before"
            }
        is Note.What.Left -> if (what.person.isMe) "You left" else "${what.person.name} left"
    }
}

/** Who is in the chat, unless its name says so already. */
internal fun whoIsIn(chat: Chat): String? {
    val others = chat.members.filterNot { it.isMe }.map { it.name }
    val names = if (others.size > 1 && chat.active) listOf("You") + others else others
    return names.joinToString().takeIf { it.isNotEmpty() && it != chat.name }
}

/** How far one's own message got, or null where there is nothing to say. */
internal fun delivered(message: Message): String? {
    when (message.unsent) {
        Unsent.QUEUED -> return "Waiting to send"
        Unsent.REFUSED -> return "Not sent"
        null -> {}
    }
    val d = message.delivery ?: return null
    return when {
        d.members == 0 -> null
        d.reached >= d.members -> "Delivered"
        d.reached == 0 && d.withFriend.isEmpty() -> "Not delivered yet"
        d.reached == 0 && d.withFriend.size >= d.members -> "Waiting with a friend"
        d.reached == 0 -> "Waiting with a friend for ${d.withFriend.size} of ${d.members}"
        d.withFriend.isEmpty() -> "Delivered to ${d.reached} of ${d.members}"
        else -> "Delivered to ${d.reached} of ${d.members}, ${d.withFriend.size} with a friend"
    }
}

/** The colour of one's own message: gold until another phone has it. */
internal fun toneOf(message: Message): BubbleTone {
    if (!message.author.isMe) return BubbleTone.PLAIN
    when (message.unsent) {
        Unsent.QUEUED -> return BubbleTone.WAITING
        Unsent.REFUSED -> return BubbleTone.NOT_SENT
        null -> {}
    }
    val d = message.delivery ?: return BubbleTone.PLAIN
    return when {
        d.members == 0 || d.reached >= d.members -> BubbleTone.PLAIN
        // Safe with friends for everyone: it no longer depends on this phone (ADR 0043).
        d.reached == 0 && d.withFriend.size < d.members -> BubbleTone.WAITING
        else -> BubbleTone.PARTLY
    }
}

/** What tapping one's own message shows: a note, then who has it and who not yet. */
internal data class Receipt(
    val note: String?,
    val have: List<String>,
    val waiting: List<String>,
    /** For whom a friend's phone keeps it until they're back (not in [waiting]). */
    val withFriend: List<String> = emptyList(),
    /** Can it still be taken back? Only while it hasn't left the phone. */
    val removable: Boolean,
)

/** What tapping [message] shows, or null for someone else's. */
internal fun receiptOf(message: Message): Receipt? {
    if (!message.author.isMe) return null
    return when (message.unsent) {
        Unsent.QUEUED -> Receipt(
            "Not sent yet. It's kept on this phone and goes as soon as the chat can be reached, also after a restart.",
            emptyList(),
            emptyList(),
            removable = true,
        )
        Unsent.REFUSED -> Receipt(
            "Not sent: this chat didn't take it, for example because you are no longer in it.",
            emptyList(),
            emptyList(),
            removable = true,
        )
        null -> {
            val d = message.delivery
            val note = when {
                d == null || d.members == 0 -> "Nobody else is in this chat now."
                d.withFriend.isNotEmpty() ->
                    "A friend who agreed to hold their mail keeps it, sealed: the friend can't read it. " +
                        "Delivered means their phone has it, not that they read it."
                else -> "Delivered means their phone has it, not that they read it."
            }
            val withFriend = d?.withFriend.orEmpty()
            Receipt(
                note,
                have = d?.have.orEmpty().map { it.name },
                waiting = d?.waiting.orEmpty().filter { it !in withFriend }.map { it.name },
                withFriend = withFriend.map { it.name },
                removable = false,
            )
        }
    }
}
