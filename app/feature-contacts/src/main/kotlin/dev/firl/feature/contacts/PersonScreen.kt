package dev.firl.feature.contacts

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Chat
import kotlinx.coroutines.Dispatchers

/** One contact: the chats shared with them, and removing them. */
@Composable
fun PersonScreen(model: PersonViewModel, onBack: () -> Unit, onOpenChat: (String) -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    LaunchedEffect(ui.gone) { if (ui.gone) onBack() }
    val name = ui.person?.name.orEmpty()
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Contact", onBack = onBack)
        Column(
            Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(vertical = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (ui.person != null) {
                Avatar(name, size = 96.dp, personId = ui.person?.id)
                Text(name, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
                val key = ui.person?.firstName
                Text(
                    if (key == name) "Met in person" else "Met in person · $key",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                TextButton(model::editName) { Text(if (key == name) "Give them a name" else "Change name") }
                SharedChats(ui.shared, onOpenChat)
                ui.vouchedFor?.let { lost ->
                    Text(
                        "You vouched: this is $lost's new phone. Their contacts follow in two days.",
                        Modifier.padding(horizontal = 20.dp),
                        textAlign = TextAlign.Center,
                    )
                } ?: TextButton(model::askVouch) { Text("Vouch: this is the new phone of…") }
            }
            ProblemText(ui.problem, Modifier.padding(horizontal = 20.dp))
        }
        if (ui.person != null && !ui.gone) {
            Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(
                    whatRemovingDoes(name, ui.shared.size),
                    Modifier.fillMaxWidth(),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
                WideOutlinedButton("Remove contact", model::ask, color = MaterialTheme.colorScheme.error)
            }
        }
    }
    ui.naming?.let { text ->
        AlertDialog(
            onDismissRequest = model::keepName,
            title = { Text("Their name") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text("Only on this phone: nobody else sees it.")
                    OutlinedTextField(text, model::nameChanged, label = { Text("Name") }, singleLine = true)
                }
            },
            confirmButton = { TextButton(model::saveName) { Text("Save") } },
            dismissButton = { TextButton(model::keepName) { Text("Cancel") } },
        )
    }
    ui.vouching?.let { others ->
        AlertDialog(
            onDismissRequest = model::keepVouch,
            title = { Text("Whose new phone is this?") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        "Only if you're with them in person and sure it's them: they lost their phone and chose " +
                            "you as a recovery friend.",
                    )
                    for (p in others) {
                        Text(
                            p.name,
                            Modifier.fillMaxWidth().clickable { model.vouchFor(p) }.padding(vertical = 12.dp),
                            style = MaterialTheme.typography.titleMedium,
                        )
                    }
                }
            },
            confirmButton = {},
            dismissButton = { TextButton(model::keepVouch) { Text("Cancel") } },
        )
    }
    if (ui.asking) {
        AlertDialog(
            onDismissRequest = model::keep,
            title = { Text("Remove $name?") },
            text = { Text(whatRemovingDoes(name, ui.shared.size) + " To be contacts again, you have to meet again.") },
            confirmButton = {
                TextButton(model::remove) { Text("Remove", color = MaterialTheme.colorScheme.error) }
            },
            dismissButton = { TextButton(model::keep) { Text("Keep") } },
        )
    }
}

@Composable
private fun SharedChats(chats: List<Chat>, onOpen: (String) -> Unit) {
    if (chats.isEmpty()) return
    Text(
        "Chats together",
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 16.dp).semantics { heading() },
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    for (chat in chats) {
        Text(
            chat.name,
            Modifier.fillMaxWidth().clickable { onOpen(chat.id) }.padding(horizontal = 20.dp, vertical = 14.dp),
            style = MaterialTheme.typography.titleMedium,
        )
    }
}

/** Says which chats are left: only this phone's owner leaves (ADR 0005). */
internal fun whatRemovingDoes(name: String, shared: Int): String = when (shared) {
    0 -> "You and $name can't be in a chat together any more."
    1 -> "You leave the chat you share with $name. $name stays in it."
    else -> "You leave the $shared chats you share with $name. $name stays in them."
}
