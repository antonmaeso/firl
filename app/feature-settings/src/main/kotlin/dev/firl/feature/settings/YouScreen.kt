package dev.firl.feature.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.designsystem.dayOf
import dev.firl.designsystem.timeOf
import dev.firl.domain.MailReport
import dev.firl.domain.MailSettings
import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.platform.Appearance
import dev.firl.platform.PhotoPicker
import kotlinx.coroutines.Dispatchers

/**
 * This phone's owner, their recovery, and the settings there are so far.
 * [onRestart] starts the app again; [onWordsRecovery] opens the recovery
 * with words and friends (ADR 0069).
 */
@Composable
fun YouScreen(
    model: YouViewModel,
    photos: PhotoPicker,
    onMeet: () -> Unit,
    onPeople: () -> Unit,
    onRestart: () -> Unit,
    onWordsRecovery: () -> Unit = {},
    onFriends: () -> Unit = {},
    onLost: () -> Unit = {},
    onKeyCheck: ((String) -> Unit) -> Unit = {},
    onRecoveryDemo: (() -> Unit)? = null,
) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    LaunchedEffect(Unit) { model.refresh() }
    val pick = photos.rememberPick(model::photoPicked, model::photoFailed)
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("You", large = true)
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            ProblemText(ui.problem, Modifier.padding(horizontal = 20.dp, vertical = 12.dp))
            ui.move?.let { MoveCard(it, onKeep = model::keepMove, onCancel = model::cancelMove) }
            Surface(
                onClick = model::editName,
                modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 16.dp),
                shape = MaterialTheme.shapes.medium,
                color = MaterialTheme.colorScheme.surfaceBright,
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Row(
                    Modifier.padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Avatar(ui.ownName ?: ui.name, photo = ui.ownPhoto)
                    Column {
                        Text(ui.ownName ?: ui.name, style = MaterialTheme.typography.titleLarge)
                        Quiet(
                            if (ui.ownName == null) {
                                "Give your name: each person you meet gets it"
                            } else {
                                "Each person you meet gets your name and photo"
                            },
                        )
                    }
                }
            }
            Row(Modifier.padding(horizontal = 12.dp)) {
                TextButton(onClick = pick) { Text(if (ui.ownPhoto == null) "Add a photo" else "Change photo") }
                if (ui.ownPhoto != null) TextButton(onClick = model::removePhoto) { Text("No photo") }
            }
            if (ui.photoProblem) {
                ProblemText("That photo couldn't be read. Try another one.", Modifier.padding(horizontal = 20.dp))
            }
            Group("Friends") {
                Entry("Meet someone", "Hold your phones together", onMeet)
                Entry("Everyone met", if (ui.met == 1) "1 person" else "${ui.met} people", onPeople)
            }
            Group("Security") {
                Entry("Your key", ui.key ?: "…")
            }
            Group("Look") {
                AppearancePicker(ui.appearance, model::chooseAppearance)
            }
            Group("Dev build") {
                val kind = if (ui.relayIsDefault) "public test relay" else "your own"
                Entry("Relay", "${ui.relay ?: "none"} · $kind", model::editRelay)
                ui.clockAheadHours?.let { h ->
                    Entry(
                        "Move the clock on",
                        "A day per tap, to try recovery friends without waiting. Now ${h}h ahead. " +
                            "Move every phone in the test on together; restarting puts it back",
                        model::moveClockOn,
                    )
                }
                ui.vouchesNeeded?.let { n ->
                    Entry(
                        "Friends needed to vouch: $n",
                        "Tap to change (3, 2, 1). Fewer than 3 is for trying recovery with one or two " +
                            "phones only; every phone in the test must use the same number",
                        model::nextVouchesNeeded,
                    )
                }
                if (ui.vouchesNeeded != null) {
                    var keyCheck by rememberSaveable { mutableStateOf("Not run yet") }
                    onRecoveryDemo?.let { demo ->
                        Entry("Recovery screens (demo)", "A fake phone to click through. Nothing is recovered", demo)
                    }
                    Entry(
                        "Key check (ADR 0069)",
                        "$keyCheck. Tap to run; it asks for your unlock twice",
                        { onKeyCheck { keyCheck = it } },
                    )
                }
            }
            // Last, so the entries above stay where scripts/phone-tests.py finds them.
            Group("Recovery") {
                Entry("Recovery with words and friends", "Set it up, recover on a new phone, or help a friend", onWordsRecovery)
                Entry(
                    "Recovery friends",
                    if (ui.friends.isEmpty()) {
                        "None yet: choose at least 3 friends who'd vouch for you in person if you lose this phone"
                    } else {
                        ui.friends.joinToString(", ") + ": they vouch for you if you lose this phone"
                    },
                    onFriends,
                )
                ui.recovery?.let { RecoveryNotes(it, ui.met) }
                if (ui.lostPhone) {
                    Entry("Your friends are vouching", "See who vouched for you so far", onLost)
                } else if (ui.recovery?.canRecover == true) {
                    Entry("Lost phone? Your friends vouch", "Meet your recovery friends with this phone", onLost)
                }
            }
            ui.mail?.let { MailSettingsGroup(it, ui.holdsFor, ui.mailAsks, model, onPeople) }
            if (ui.hasMailMonitor) {
                Group("Dev build: mailboxes") {
                    Entry(
                        "Mailbox monitor",
                        "What this phone holds, left with friends, passed on, picked up, refused and let expire",
                        model::readMailMonitor,
                    )
                }
            }
            if (model.canShareDebugLog) {
                Group("Help") {
                    Entry(
                        "Share debug log",
                        "What firl did lately, for finding bugs. It holds no messages, names or contacts",
                        model::shareDebugLog,
                    )
                }
            }
        }
    }
    ui.editing?.let { RelayDialog(it, ui.relayProblem, model, onRestart) }
    ui.editingName?.let { NameDialog(it, model) }
    ui.mailReport?.let { MailMonitorDialog(it, model) }
    if (ui.turningMailOff) {
        AlertDialog(
            onDismissRequest = model::keepMailOn,
            title = { Text("Stop holding mail?") },
            text = {
                Text(
                    "Your phone holds mail for ${ui.holdsFor.joinToString()}. They'll be told, and have to ask you " +
                        "again if you turn it back on. What your phone has now, they can still pick up.",
                )
            },
            confirmButton = { TextButton(model::turnMailOff) { Text("Stop") } },
            dismissButton = { TextButton(model::keepMailOn) { Text("Cancel") } },
        )
    }
}

/** Holding friends' mail (ADR 0043): whether, how much, and the largest message. */
@Composable
private fun MailSettingsGroup(
    mail: MailSettings,
    holdsFor: List<String>,
    asks: List<String>,
    model: YouViewModel,
    onPeople: () -> Unit,
) = Group("Mail for friends") {
    Row(
        Modifier.fillMaxWidth().toggleable(mail.on, role = Role.Switch, onValueChange = model::holdMail)
            .padding(horizontal = 20.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text("Hold mail for friends", style = MaterialTheme.typography.titleMedium)
            Quiet(
                when {
                    !mail.on -> "Off: your phone keeps and passes on nothing for others"
                    holdsFor.isEmpty() -> "For nobody yet. Friends can ask, and you say yes or no to each"
                    else -> "For ${holdsFor.joinToString()}. Sealed: you can't read it"
                },
            )
        }
        Switch(mail.on, onCheckedChange = null)
    }
    if (asks.isNotEmpty()) Entry("Waiting for your answer", asks.joinToString(), onPeople)
    if (mail.on) {
        Choice("Space for all friends together", MailSettings.TOTALS_MB, mail.totalMb, "MB", model::chooseMailTotal)
        Choice("Largest message", MailSettings.LARGEST_KB, mail.largestKb, "KB", model::chooseLargestMail)
    }
}

/** One of a few sizes, side by side. */
@Composable
private fun Choice(title: String, sizes: List<Int>, chosen: Int, unit: String, onChoose: (Int) -> Unit) = Column(
    Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp),
) {
    Text("$title, in $unit", style = MaterialTheme.typography.titleMedium)
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        sizes.forEachIndexed { i, size ->
            SegmentedButton(
                selected = size == chosen,
                onClick = { onChoose(size) },
                shape = SegmentedButtonDefaults.itemShape(i, sizes.size),
            ) { Text("$size") }
        }
    }
}

/** Dev builds: how friend mailboxes are used on this phone. */
@Composable
private fun MailMonitorDialog(report: MailReport, model: YouViewModel) = AlertDialog(
    onDismissRequest = model::closeMailMonitor,
    title = { Text("Mailbox monitor") },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            MonitorPart("Held here for friends", report.held)
            MonitorPart("Waiting for people who are away", report.left)
            MonitorPart("To pass on now", listOf("${report.toPass}"))
            MonitorPart("Since the app started, newest first", report.steps.map { "${timeOf(it.atSecs)}  ${it.what}" })
        }
    },
    confirmButton = { TextButton(model::readMailMonitor) { Text("Refresh") } },
    dismissButton = { TextButton(model::closeMailMonitor) { Text("Close") } },
)

@Composable
private fun MonitorPart(title: String, lines: List<String>) {
    Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
    for (line in lines.ifEmpty { listOf("Nothing") }) Quiet(line)
}

/**
 * A move from this phone's key that its friends signed, which the owner
 * didn't ask for (K153, ADR 0063 part 7): cancel it, or say it's them.
 */
@Composable
private fun MoveCard(move: MoveAsk, onKeep: () -> Unit, onCancel: () -> Unit) = Surface(
    modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
    shape = MaterialTheme.shapes.medium,
    color = MaterialTheme.colorScheme.errorContainer,
) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Your friends are moving this account to a new phone", style = MaterialTheme.typography.titleSmall)
        Text(
            "${move.friends.joinToString(", ")} signed it. It takes effect in 48 hours unless you cancel it. " +
                "Cancel it if you didn't ask for it.",
            style = MaterialTheme.typography.bodyMedium,
        )
        WideButton("Cancel the move", onCancel)
        WideOutlinedButton("It's me", onKeep)
    }
}

/** A recovery under way on this phone, and a warning when none can work. */
@Composable
private fun RecoveryNotes(r: RecoveryStatus, met: Int) {
    val state = r.state
    if (state is RecoveryState.Recovering) {
        val found = if (met == 1) "1 friend" else "$met friends"
        Entry("Recovering", "Since ${onDay(state.sinceSecs)}: friends' phones find this one as they come online. $found so far")
    }
    if (!r.hasDirectory) {
        Text(
            "No connection to the directory: recovery can't start, and friends who moved can't be found",
            Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error,
        )
    }
}

/** "today", "yesterday" or "on Mon 3 Dec". */
private fun onDay(secs: Long): String = when (val day = dayOf(secs)) {
    "Today", "Yesterday" -> day.lowercase()
    else -> "on $day"
}

@Composable
private fun NameDialog(text: String, model: YouViewModel) = AlertDialog(
    onDismissRequest = model::keepName,
    title = { Text("Your name") },
    text = {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("Kept on this phone only. Friends give you their own name for you.")
            OutlinedTextField(
                value = text,
                onValueChange = model::nameChanged,
                label = { Text("Your name") },
                singleLine = true,
            )
        }
    },
    confirmButton = { TextButton(model::saveName) { Text("Save") } },
    dismissButton = { TextButton(model::keepName) { Text("Cancel") } },
)

@Composable
private fun RelayDialog(text: String, problem: String?, model: YouViewModel, onRestart: () -> Unit) = AlertDialog(
    onDismissRequest = model::keepRelay,
    title = { Text("Relay") },
    text = {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(
                "Empty: the public test relay. Friends look for you at the relay you used last, " +
                    "so change one phone at a time, and write each other in between.",
            )
            OutlinedTextField(
                value = text,
                onValueChange = model::relayChanged,
                label = { Text("Your own relay") },
                placeholder = { Text("http://192.168.1.50:3340") },
                singleLine = true,
            )
            ProblemText(problem)
        }
    },
    confirmButton = { TextButton({ if (model.saveRelay()) onRestart() }) { Text("Save and restart") } },
    dismissButton = { TextButton(model::keepRelay) { Text("Cancel") } },
)

/** System, Light or Dark, side by side. */
@Composable
private fun AppearancePicker(chosen: Appearance, onChoose: (Appearance) -> Unit) = Column(
    Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp),
) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        Appearance.entries.forEachIndexed { i, choice ->
            SegmentedButton(
                selected = choice == chosen,
                onClick = { onChoose(choice) },
                shape = SegmentedButtonDefaults.itemShape(i, Appearance.entries.size),
            ) { Text(choice.label) }
        }
    }
    Quiet(if (chosen == Appearance.SYSTEM) "Light or dark as the phone is set" else "Always ${chosen.label.lowercase()}")
}

private val Appearance.label
    get() = when (this) {
        Appearance.SYSTEM -> "System"
        Appearance.LIGHT -> "Light"
        Appearance.DARK -> "Dark"
    }

@Composable
private fun Group(title: String, entries: @Composable ColumnScope.() -> Unit) = Column {
    Text(
        title,
        Modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 4.dp).semantics { heading() },
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    entries()
}

@Composable
private fun Entry(title: String, detail: String, onClick: (() -> Unit)? = null) = Column(
    Modifier.fillMaxWidth()
        .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
        .padding(horizontal = 20.dp, vertical = 12.dp),
) {
    Text(title, style = MaterialTheme.typography.titleMedium)
    Quiet(detail)
}

@Composable
private fun Quiet(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
