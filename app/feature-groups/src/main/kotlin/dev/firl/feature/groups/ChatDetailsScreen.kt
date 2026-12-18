package dev.firl.feature.groups

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Person

/** Who is in a chat; adding someone and leaving. */
@Composable
fun ChatDetailsScreen(model: ChatDetailsViewModel, onBack: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    val chat = ui.chat
    Column(Modifier.fillMaxSize()) {
        FirlTopBar(chat?.name.orEmpty(), subtitle = chat?.let { people(it.members.size) }, onBack = onBack)
        if (chat == null) {
            ProblemText(ui.problem, Modifier.padding(20.dp))
            return@Column
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
            items(chat.members.sortedByDescending { it.isMe }, key = { it.id }) { p ->
                PersonRow(p, if (p.isMe) "You" else p.name)
            }
        }
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            ProblemText(ui.problem)
            if (chat.active) {
                ui.adding?.let { Text("Adding ${it.name}…", color = MaterialTheme.colorScheme.onSurfaceVariant) }
                if (ui.others.isNotEmpty() && ui.adding == null) WideButton("Add someone", { model.choose(true) })
                WideOutlinedButton("Leave chat", { model.askToLeave(true) }, color = MaterialTheme.colorScheme.error)
            } else {
                Text("You're no longer in this chat.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
    if (ui.choosing) ChooseDialog(ui.others, model)
    if (ui.asking) {
        AlertDialog(
            onDismissRequest = { model.askToLeave(false) },
            title = { Text("Leave this chat?") },
            text = { Text("You keep the messages, but can't write or get new ones. Someone in the chat can add you again.") },
            confirmButton = { TextButton(model::leave) { Text("Leave", color = MaterialTheme.colorScheme.error) } },
            dismissButton = { TextButton({ model.askToLeave(false) }) { Text("Stay") } },
        )
    }
}

@Composable
private fun ChooseDialog(others: List<Person>, model: ChatDetailsViewModel) = AlertDialog(
    onDismissRequest = { model.choose(false) },
    title = { Text("Add someone") },
    text = {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Everyone here must have met them in person. They can read new messages, not earlier ones.")
            LazyColumn(Modifier.heightIn(max = 320.dp)) {
                items(others, key = { it.id }) { p -> PersonRow(p, p.name, Modifier.clickable { model.add(p) }) }
            }
        }
    },
    confirmButton = { TextButton({ model.choose(false) }) { Text("Cancel") } },
)

@Composable
private fun PersonRow(person: Person, name: String, modifier: Modifier = Modifier) = Row(
    modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    Avatar(person.name, size = 40.dp, personId = person.id)
    Text(name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

private fun people(n: Int) = if (n == 1) "1 person" else "$n people"
