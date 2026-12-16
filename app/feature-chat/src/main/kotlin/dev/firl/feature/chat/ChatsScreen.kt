package dev.firl.feature.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.BarAction
import dev.firl.designsystem.FirlIcons
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.TouchPicture
import dev.firl.designsystem.WideButton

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
    val today = rememberToday()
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
                        ui.clockBehindMinutes?.let { ClockBehind(it) }
                        // `me` is there once the phone was read: until then nothing is missing.
                        if (ui.me != null && ui.chats.isEmpty()) {
                            if (ui.contacts == 0) {
                                MeetFirst(onMeet)
                            } else {
                                Text("No chats yet: start one.", style = MaterialTheme.typography.bodyLarge)
                            }
                        }
                    }
                }
                items(ui.chats, key = { it.id }) { chat -> ChatRow(chat, today) { onOpen(chat.id) } }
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

/** Home before meeting anyone. */
@Composable
private fun MeetFirst(onMeet: () -> Unit) = Column(
    Modifier.fillMaxWidth().padding(top = 24.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
    verticalArrangement = Arrangement.spacedBy(16.dp),
) {
    TouchPicture(Modifier.fillMaxWidth().height(180.dp))
    Text(
        "Meet someone in person first",
        Modifier.semantics { heading() },
        style = MaterialTheme.typography.headlineMedium,
        textAlign = TextAlign.Center,
    )
    Text(
        "firl only connects phones that have been side by side. Find a friend, open Meet on both phones, " +
            "and tap them back to back.",
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
    )
    WideButton("Meet someone", onMeet, icon = FirlIcons.Touch)
}

/** K120: messages from others wait while this phone's clock is behind. */
@Composable
private fun ClockBehind(minutes: Long) = Text(
    clockBehindText(minutes),
    Modifier.testTag("clock-behind"),
    style = MaterialTheme.typography.bodyMedium,
    color = MaterialTheme.colorScheme.error,
)

/** What the chats list says when this phone's clock is [minutes] behind. */
internal fun clockBehindText(minutes: Long): String {
    val by = if (minutes < 120) "$minutes minutes" else "${minutes / 60} hours"
    return "This phone's clock seems $by behind, so new messages wait until it's right. " +
        "Turn on automatic date and time in the phone's settings."
}
