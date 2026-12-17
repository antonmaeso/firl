package dev.firl.feature.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.shortWhen
import dev.firl.domain.Chat
import java.time.ZonedDateTime

/** The line under a chat's name: its last message, and who wrote it where that isn't clear. */
internal fun preview(chat: Chat): String {
    val last = chat.last
    val waiting = chat.waiting
    return when {
        waiting?.problem != null -> "Can't be made: ${waiting.problem}"
        waiting != null -> "Waiting for their phones…"
        !chat.active -> "You left this chat"
        last == null -> "No messages yet"
        else -> {
            val text = last.text?.replace(Regex("\\s+"), " ") ?: "Waiting for its key"
            when {
                last.author.isMe -> "You: $text"
                chat.members.size > 2 && last.text != null -> "${last.author.name}: $text"
                else -> text
            }
        }
    }
}

/** More than this is only "a lot". */
private const val MANY = 99

@Composable
internal fun ChatRow(chat: Chat, today: ZonedDateTime, onOpen: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(horizontal = 20.dp, vertical = 12.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    val scheme = MaterialTheme.colorScheme
    val new = chat.unread > 0
    // A chat with one other person shows their photo, if they sent one.
    val other = chat.members.filterNot { it.isMe }.singleOrNull()
    Avatar(chat.name, personId = other?.id)
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                chat.name,
                Modifier.weight(1f),
                style = MaterialTheme.typography.titleMedium,
                color = if (chat.active) scheme.onSurface else scheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (chat.lastAtSecs > 0) {
                Text(
                    shortWhen(chat.lastAtSecs, today),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (new) scheme.primary else scheme.onSurfaceVariant,
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                preview(chat),
                Modifier.weight(1f),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                fontWeight = if (new) FontWeight.SemiBold else null,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (new) Unread(chat.unread)
        }
    }
}

@Composable
private fun Unread(count: Int) = Box(
    Modifier.defaultMinSize(minWidth = 22.dp, minHeight = 22.dp)
        .background(MaterialTheme.colorScheme.primary, CircleShape)
        .padding(horizontal = 6.dp),
    contentAlignment = Alignment.Center,
) {
    Text(
        if (count > MANY) "$MANY+" else "$count",
        Modifier.semantics { contentDescription = "$count unread" },
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onPrimary,
    )
}
