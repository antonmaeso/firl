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
import dev.firl.domain.MailHelp
import dev.firl.domain.MailWith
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
                Mail(name, ui.mail, model)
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
    if (ui.answeringMail) {
        AlertDialog(
            onDismissRequest = model::answerMailLater,
            title = { Text("Hold $name's mail?") },
            text = {
                Text(
                    "While $name's phone is off, your phone keeps messages for them, up to 1 MB and 14 days. They are " +
                        "sealed: you can't read them, and firl doesn't show you them. Your phone does handle who " +
                        "handed them over, when, how big they are, and when $name picks them up. " +
                        "It uses a little battery and data. You can stop at any time.",
                )
            },
            confirmButton = { TextButton({ model.answerMail(true) }) { Text("Hold their mail") } },
            dismissButton = { TextButton({ model.answerMail(false) }) { Text("No") } },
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

/** Holding each other's mail (ADR 0043): what is agreed, and what can be asked, answered or stopped. */
@Composable
private fun Mail(name: String, mail: MailWith, model: PersonViewModel) {
    Text(
        "Mail while a phone is off",
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 16.dp).semantics { heading() },
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    if (mail.asksMe) {
        MailLine("$name asks you to hold their mail while their phone is off.", "Read and answer", model::readMailRequest)
    }
    if (mail.iHold) MailLine("Your phone holds $name's mail while theirs is off.", "Stop holding their mail", model::stopHolding)
    val (line, action) = theirMail(name, mail.they)
    val stops = mail.they == MailHelp.ASKED || mail.they == MailHelp.YES
    MailLine(line, action, if (stops) model::stopAsking else model::askToHold)
}

/** Whether they hold this phone's mail, in words, and what can be done about it. */
internal fun theirMail(name: String, they: MailHelp): Pair<String, String> = when (they) {
    MailHelp.NOT_ASKED ->
        "$name could hold messages for you while your phone is off. They can't read them. " +
            "Your contacts are told that $name does." to "Ask them to hold your mail"
    MailHelp.ASKED -> "You asked $name to hold your mail. They haven't answered yet." to "Take the question back"
    MailHelp.YES -> "$name holds your mail while your phone is off." to "Stop using their phone"
    MailHelp.NO -> "$name doesn't want to hold your mail." to "Ask again"
    MailHelp.STOPPED -> "$name doesn't hold your mail any more." to "Ask again"
}

@Composable
private fun MailLine(text: String, action: String, onClick: () -> Unit) {
    Text(text, Modifier.fillMaxWidth().padding(horizontal = 20.dp), style = MaterialTheme.typography.bodyMedium)
    TextButton(onClick, Modifier.padding(horizontal = 8.dp)) { Text(action) }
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
