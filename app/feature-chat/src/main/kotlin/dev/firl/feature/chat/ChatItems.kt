package dev.firl.feature.chat

import dev.firl.designsystem.dayOf
import dev.firl.domain.Chat
import dev.firl.domain.Message
import dev.firl.domain.Note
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
    val d = message.delivery ?: return null
    return when {
        d.members == 0 -> null
        d.reached >= d.members -> "Delivered"
        d.reached == 0 -> "Not delivered yet"
        else -> "Delivered to ${d.reached} of ${d.members}"
    }
}
