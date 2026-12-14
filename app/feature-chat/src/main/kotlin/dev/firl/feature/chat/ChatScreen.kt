package dev.firl.feature.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.BarAction
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.MessageBubble
import dev.firl.designsystem.ProblemText

/** One chat: messages, oldest first, and a field to write. [onBack] shows a back arrow. */
@Composable
fun ChatScreen(model: ChatViewModel, onBack: (() -> Unit)? = null, onDetails: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    val list = rememberLazyListState()
    LifecycleResumeEffect(model) {
        model.shown(true)
        onPauseOrDispose { model.shown(false) }
    }
    LaunchedEffect(ui.messages.size) { if (ui.messages.isNotEmpty()) list.animateScrollToItem(ui.messages.size - 1) }
    val group = (ui.chat?.members?.count { !it.isMe } ?: 0) > 1
    Column(Modifier.fillMaxSize().imePadding()) {
        FirlTopBar(
            title = ui.chat?.name ?: "",
            subtitle = ui.chat?.members?.joinToString { it.name },
            onBack = onBack,
        ) { BarAction("Details", onDetails) }
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth(),
            state = list,
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(ui.messages, key = { it.id }) { m ->
                Column(
                    Modifier.fillMaxWidth(),
                    horizontalAlignment = if (m.author.isMe) Alignment.End else Alignment.Start,
                ) {
                    MessageBubble(m.text, mine = m.author.isMe, author = if (group) m.author.name else null)
                }
            }
        }
        ProblemText(ui.problem, Modifier.padding(horizontal = 16.dp))
        if (ui.chat?.active == false) {
            Text(
                "You're no longer in this chat. Your messages stay here.",
                Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 16.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        } else {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Row(
                Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerLowest)
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = ui.draft,
                    onValueChange = model::draftChanged,
                    modifier = Modifier.weight(1f),
                    placeholder = { Text("Message") },
                    shape = RoundedCornerShape(24.dp),
                    colors = OutlinedTextFieldDefaults.colors(
                        unfocusedContainerColor = MaterialTheme.colorScheme.background,
                        focusedContainerColor = MaterialTheme.colorScheme.background,
                    ),
                )
                Button(onClick = model::send, enabled = !ui.sending && ui.draft.isNotBlank()) { Text("Send") }
            }
        }
    }
}
