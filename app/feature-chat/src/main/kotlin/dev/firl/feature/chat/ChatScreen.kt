package dev.firl.feature.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.BarAction
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.MessageBubble
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.timeOf
import dev.firl.domain.ChatWaiting
import dev.firl.domain.Message
import kotlinx.coroutines.Dispatchers

/** One chat: messages, oldest first, and a field to write. [onBack] shows a back arrow. */
@Composable
fun ChatScreen(
    model: ChatViewModel,
    onBack: (() -> Unit)? = null,
    onMade: (String) -> Unit = {},
    onDetails: () -> Unit,
) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    val list = rememberLazyListState()
    LifecycleResumeEffect(model) {
        model.shown(true)
        onPauseOrDispose { model.shown(false) }
    }
    val today = rememberToday()
    val items = remember(ui.messages, ui.notes, today) { chatItems(ui.messages, ui.notes, today) }
    LaunchedEffect(items.size) { if (items.isNotEmpty()) list.animateScrollToItem(items.size - 1) }
    val group = (ui.chat?.members?.count { !it.isMe } ?: 0) > 1
    LaunchedEffect(ui.madeId) { ui.madeId?.let(onMade) }
    LaunchedEffect(ui.cancelled) { if (ui.cancelled) onBack?.invoke() }
    val waiting = ui.chat?.waiting
    if (waiting != null) {
        Column(Modifier.fillMaxSize()) {
            FirlTopBar(title = ui.chat?.name ?: "", subtitle = ui.chat?.let(::whoIsIn), onBack = onBack)
            WaitingChat(waiting, onCancel = model::cancelWaiting)
            ProblemText(ui.problem, Modifier.padding(horizontal = 16.dp))
        }
        return
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        FirlTopBar(
            title = ui.chat?.name ?: "",
            subtitle = ui.chat?.let(::whoIsIn),
            onBack = onBack,
        ) { BarAction("Details", onDetails) }
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth(),
            state = list,
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(items, key = { it.key }) { item ->
                when (item) {
                    is ChatItem.Day -> DayHeading(item.name)
                    is ChatItem.Happened -> Happened(inWords(item.note))
                    is ChatItem.Line -> Line(item.message, inGroup = group, onOpen = model::open)
                }
            }
        }
        ProblemText(ui.problem, Modifier.padding(horizontal = 16.dp))
        ui.openedMessage?.let { ReceiptDialog(it, onClose = model::close, onRemove = model::discardOpened) }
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

@Composable
private fun DayHeading(name: String) = Text(
    name,
    Modifier.fillMaxWidth().padding(vertical = 4.dp).semantics { heading() },
    style = MaterialTheme.typography.labelMedium,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    textAlign = TextAlign.Center,
)

@Composable
private fun Happened(text: String) = Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
    val scheme = MaterialTheme.colorScheme
    Text(
        text,
        Modifier.background(scheme.primaryContainer, RoundedCornerShape(14.dp)).padding(horizontal = 12.dp, vertical = 6.dp),
        style = MaterialTheme.typography.bodySmall,
        color = scheme.onPrimaryContainer,
        textAlign = TextAlign.Center,
    )
}

@Composable
private fun Line(message: Message, inGroup: Boolean, onOpen: (String) -> Unit) = Column(
    Modifier.fillMaxWidth(),
    horizontalAlignment = if (message.author.isMe) Alignment.End else Alignment.Start,
) {
    MessageBubble(
        message.text,
        mine = message.author.isMe,
        author = message.author.name.takeIf { inGroup },
        footer = listOfNotNull(timeOf(message.sentAtSecs), delivered(message)).joinToString(" · "),
        tone = toneOf(message),
        onClick = if (message.author.isMe) ({ onOpen(message.id) }) else null,
    )
}

/** Who has one of one's own messages, and who not yet; an unsent one can be taken back. */
@Composable
private fun ReceiptDialog(message: Message, onClose: () -> Unit, onRemove: () -> Unit) {
    val r = receiptOf(message) ?: return
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(delivered(message) ?: "Your message") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (r.have.isNotEmpty()) People("Delivered to", r.have)
                if (r.withFriend.isNotEmpty()) People("Waiting with a friend until they're back", r.withFriend)
                if (r.waiting.isNotEmpty()) People("Not delivered yet", r.waiting)
                r.note?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("Close") } },
        dismissButton = if (r.removable) {
            { TextButton(onClick = onRemove) { Text("Remove", color = MaterialTheme.colorScheme.error) } }
        } else {
            null
        },
    )
}

@Composable
private fun People(heading: String, names: List<String>) = Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
    Text(heading, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
    names.forEach { Text(it, style = MaterialTheme.typography.bodyMedium) }
}

/** A chat not made yet (ADR 0064): why, and a way to give up. */
@Composable
private fun WaitingChat(waiting: ChatWaiting, onCancel: () -> Unit) = Column(
    Modifier.fillMaxWidth().padding(24.dp).testTag("waiting-chat"),
    verticalArrangement = Arrangement.spacedBy(16.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    Text(
        waiting.problem?.let { "This chat can't be made: $it." }
            ?: "Waiting for their phones. firl keeps trying, also while the app is closed, " +
            "and makes the chat as soon as one of them answers.",
        style = MaterialTheme.typography.bodyLarge,
        textAlign = TextAlign.Center,
    )
    OutlinedButton(onClick = onCancel) { Text(if (waiting.problem != null) "Remove" else "Cancel") }
}
