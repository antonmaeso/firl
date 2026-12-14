package dev.firl.feature.chat

import dev.firl.designsystem.BubbleTone
import dev.firl.designsystem.dayOf
import dev.firl.domain.Chat
import dev.firl.domain.Message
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
        d.reached == 0 -> "Not delivered yet"
        else -> "Delivered to ${d.reached} of ${d.members}"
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
        d.reached == 0 -> BubbleTone.WAITING
        else -> BubbleTone.PARTLY
    }
}

/** What tapping one's own message shows: a note, then who has it and who not yet. */
internal data class Receipt(
    val note: String?,
    val have: List<String>,
    val waiting: List<String>,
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
                else -> "Delivered means their phone has it, not that they read it."
            }
            Receipt(note, d?.have.orEmpty().map { it.name }, d?.waiting.orEmpty().map { it.name }, removable = false)
        }
    }
}
