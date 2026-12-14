package dev.firl.feature.chat

import dev.firl.designsystem.dayOf
import dev.firl.domain.Chat
import dev.firl.domain.Message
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
}

/**
 * [messages] with a heading wherever the day changes. They stay in the order
 * every phone shows, even where someone's clock was wrong.
 */
internal fun withDays(messages: List<Message>, now: ZonedDateTime = ZonedDateTime.now()): List<ChatItem> = buildList {
    var day: String? = null
    for (m in messages) {
        val its = dayOf(m.sentAtSecs, now)
        if (its != day) add(ChatItem.Day(its, "day-${m.id}"))
        day = its
        add(ChatItem.Line(m))
    }
}

/** Who is in the chat, unless its name says so already. */
internal fun whoIsIn(chat: Chat): String? {
    val others = chat.members.filterNot { it.isMe }.map { it.name }
    val names = if (others.size > 1 && chat.active) listOf("You") + others else others
    return names.joinToString().takeIf { it.isNotEmpty() && it != chat.name }
}
