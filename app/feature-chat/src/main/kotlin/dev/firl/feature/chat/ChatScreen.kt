package dev.firl.feature.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.ProblemText

/** One chat: messages, oldest first, and a field to write. */
@Composable
fun ChatScreen(model: ChatViewModel) {
    val ui by model.ui.collectAsStateWithLifecycle()
    val list = rememberLazyListState()
    LaunchedEffect(ui.messages.size) { if (ui.messages.isNotEmpty()) list.animateScrollToItem(ui.messages.size - 1) }
    Column(Modifier.fillMaxSize().imePadding().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(ui.chat?.name ?: "", style = MaterialTheme.typography.headlineSmall)
        Text(ui.chat?.members?.joinToString { it.name }.orEmpty(), style = MaterialTheme.typography.bodySmall)
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), state = list) {
            items(ui.messages, key = { it.id }) { m ->
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 4.dp),
                    horizontalAlignment = if (m.author.isMe) Alignment.End else Alignment.Start,
                ) {
                    Text(m.author.name, style = MaterialTheme.typography.labelSmall)
                    if (m.text != null) {
                        Text(m.text!!)
                    } else {
                        Text("Locked: waiting for its key", fontStyle = FontStyle.Italic)
                    }
                }
            }
        }
        ProblemText(ui.problem)
        if (ui.chat?.active != false) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = ui.draft,
                    onValueChange = model::draftChanged,
                    modifier = Modifier.weight(1f),
                    placeholder = { Text("Message") },
                )
                Button(onClick = model::send, enabled = !ui.sending && ui.draft.isNotBlank()) { Text("Send") }
            }
        }
    }
}
