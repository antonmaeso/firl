package dev.firl.feature.chat

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.BarAction
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText

/** The home screen: chats, and ways to meet someone or start a group. */
@Composable
fun ChatsScreen(
    model: ChatsViewModel,
    onOpen: (chatId: String) -> Unit,
    onMeet: () -> Unit,
    onNewGroup: () -> Unit,
) {
    val ui by model.ui.collectAsStateWithLifecycle()
    LaunchedEffect(Unit) { model.refresh() }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Chats", large = true) { BarAction("Meet someone", onMeet) }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 96.dp)) {
                item {
                    Column(Modifier.padding(horizontal = 20.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        ui.me?.let {
                            Text(
                                "You are ${it.name} · ${ui.contacts} contacts",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        ProblemText(ui.problem)
                        if (ui.chats.isEmpty()) {
                            Text(
                                if (ui.contacts == 0) "Meet someone in person first." else "No chats yet: start one.",
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                }
                items(ui.chats, key = { it.id }) { chat ->
                    Row(
                        Modifier.fillMaxWidth().clickable { onOpen(chat.id) }.padding(horizontal = 20.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Avatar(chat.name)
                        Column(Modifier.weight(1f)) {
                            Text(
                                chat.name,
                                style = MaterialTheme.typography.titleMedium,
                                color = if (chat.active) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                chat.members.filterNot { it.isMe }.joinToString { it.name } + if (chat.active) "" else " · you left",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
            if (ui.contacts > 0) {
                ExtendedFloatingActionButton(
                    onClick = onNewGroup,
                    containerColor = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary,
                    modifier = Modifier.align(Alignment.BottomEnd).padding(20.dp),
                ) { Text("New chat") }
            }
        }
    }
}
