package dev.firl.feature.chat

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Chats", style = MaterialTheme.typography.headlineMedium)
        ui.me?.let { Text("You are ${it.name} · ${ui.contacts} contacts", style = MaterialTheme.typography.bodySmall) }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Button(onClick = onMeet) { Text("Meet someone") }
            OutlinedButton(onClick = onNewGroup, enabled = ui.contacts > 0) { Text("New chat") }
        }
        ProblemText(ui.problem)
        if (ui.chats.isEmpty()) {
            Text(if (ui.contacts == 0) "Meet someone in person first." else "No chats yet: start one.")
        }
        LazyColumn(Modifier.fillMaxWidth()) {
            items(ui.chats, key = { it.id }) { chat ->
                Column(Modifier.fillMaxWidth().clickable { onOpen(chat.id) }.padding(vertical = 12.dp)) {
                    Text(chat.name, style = MaterialTheme.typography.titleMedium)
                    Text(
                        chat.members.filterNot { it.isMe }.joinToString { it.name } + if (chat.active) "" else " · you left",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                HorizontalDivider()
            }
        }
    }
}
