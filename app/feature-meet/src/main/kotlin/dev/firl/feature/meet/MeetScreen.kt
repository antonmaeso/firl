package dev.firl.feature.meet

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlIcons
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.NoteCard
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.QrCode
import dev.firl.designsystem.StatusChip
import dev.firl.designsystem.Steps
import dev.firl.designsystem.TouchPicture
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Emoji
import dev.firl.domain.Person
import dev.firl.platform.PhoneTouch
import dev.firl.platform.QrScanner
import dev.firl.platform.TouchState
import kotlinx.coroutines.Dispatchers

/** Touch phones and confirm. Codes (QR or pasted) are one tap away, or shown when there is no NFC. */
@Composable
fun MeetScreen(model: MeetViewModel, scanner: QrScanner, phoneTouch: PhoneTouch, onDone: () -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    val touch = phoneTouch.rememberTouch(ui.touchAttempt, model::codeForTouch, model::touched, model::touchFailed)
    var codes by rememberSaveable { mutableStateOf(false) }
    val buzz = LocalHapticFeedback.current
    LaunchedEffect(ui.confirm, ui.met) {
        if (ui.confirm != null || ui.met != null) buzz.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Meet someone", onBack = onDone)
        val asked = ui.confirm
        val other = ui.waitingFor ?: ui.met
        when {
            asked != null -> Confirm(asked, ui, model::confirm, model::notThem)
            other != null -> Finish(other.name, ui, onDone)
            codes || touch == TouchState.MISSING -> Codes(
                ui, model, scanner, onDone,
                onTouch = { codes = false }.takeIf { touch != TouchState.MISSING },
            )
            else -> Touch(ui, touch, model::startTouch, onCodes = { codes = true }, onDone)
        }
    }
}

@Composable
internal fun Touch(
    ui: MeetState,
    touch: TouchState,
    onStart: () -> Unit,
    onCodes: () -> Unit,
    onDone: () -> Unit,
) = Step(
    ui.step,
    content = {
        TouchPicture(Modifier.fillMaxWidth().height(210.dp))
        if (touch == TouchState.READY) {
            Title("Touch phones to meet")
            Explain("Both open Meet someone. Hold the phones back to back and keep still until both phones ask.")
            StatusChip("NFC is on", FirlIcons.Touch)
        } else {
            Title("NFC is off")
            Explain("Switch it on in the phone's settings to meet by touching phones.")
        }
        ui.status?.let { Text(it, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center) }
        ui.secondsLeft?.let { TimeLeft(it) }
        ProblemText(ui.problem)
    },
    end = {
        NoteCard(
            "The touch only swaps a short code. The rest goes over the internet, end-to-end encrypted: " +
                "both phones then show the same emoji, and nothing is saved until you both confirm.",
            FirlIcons.Online,
        )
        // NFC already listens while this screen is shown: this starts it again
        // by hand, e.g. when a touch did nothing.
        if (touch == TouchState.READY) WideButton("Start touch", onStart, icon = FirlIcons.Touch)
        WideOutlinedButton("Done", onDone)
        TextButton(onCodes, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
            Icon(FirlIcons.Code, contentDescription = null, Modifier.padding(end = 8.dp).size(20.dp))
            Text("Use a code instead")
        }
    },
)

@Composable
internal fun Confirm(asked: Person, ui: MeetState, onConfirm: () -> Unit, onNotThem: () -> Unit) = Step(
    ui.step,
    content = {
        val emoji = ui.meeting?.emoji.orEmpty()
        if (emoji.isEmpty()) {
            Box(
                Modifier.padding(top = 48.dp).size(88.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                val tint = MaterialTheme.colorScheme.onPrimaryContainer
                Icon(FirlIcons.Touch, contentDescription = null, Modifier.size(40.dp), tint = tint)
            }
        } else {
            EmojiRow(emoji)
        }
        Title("Is this ${asked.name}?")
        if (emoji.isNotEmpty()) {
            Explain(
                "Both phones must show these ${emoji.size} emoji, in this order. If they differ, " +
                    "tap Not them: someone may be in between.",
            )
        }
        // Always the name from their key: the other phone can only show that.
        Explain("Their phone must say it is ${asked.firstName}. On this one, you are ${ui.myName}.")
        ui.secondsLeft?.let { TimeLeft(it) }
        ProblemText(ui.problem)
    },
    end = {
        WideButton("Confirm", onConfirm, icon = FirlIcons.Check)
        WideOutlinedButton("Not them", onNotThem, color = MaterialTheme.colorScheme.error)
    },
)

/** The emoji to compare: big, with their names below (also read out by screen readers). */
@Composable
private fun EmojiRow(emoji: List<Emoji>) = Row(
    Modifier.fillMaxWidth().padding(top = 24.dp),
    horizontalArrangement = Arrangement.SpaceEvenly,
) {
    for (e in emoji) {
        Column(
            Modifier.semantics(mergeDescendants = true) { },
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(e.symbol, style = MaterialTheme.typography.displayMedium)
            Text(e.name, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** This side confirmed: what is done, and what the other person still has to do. */
@Composable
internal fun Finish(name: String, ui: MeetState, onDone: () -> Unit) {
    val met = ui.met != null
    Step(
        ui.step,
        content = {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Avatar(name, size = 56.dp)
                Column {
                    Text(
                        if (met) "Met $name" else "Waiting for $name",
                        style = MaterialTheme.typography.titleLarge,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    Text(
                        if (met) "You can chat now." else "You confirmed. They still have to.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(18.dp)) {
                Stage(Progress.DONE, "Phones touched", "The same emoji on both phones")
                Stage(Progress.DONE, "You confirmed", "Your phone signed: you met $name")
                Stage(
                    if (met) Progress.DONE else Progress.NOW,
                    if (met) "They confirmed" else "They confirm",
                    "Whoever confirms second finishes it for both",
                )
                Stage(
                    if (met) Progress.DONE else Progress.LATER,
                    "Contact added",
                    "Finished over the internet, end-to-end encrypted",
                )
            }
            ui.secondsLeft?.let { TimeLeft(it) }
        },
        end = {
            if (!met) {
                NoteCard(
                    "Both phones need internet to finish. If they say Not them, nothing is kept.",
                    FirlIcons.Online,
                )
            }
            if (met) WideButton("Done", onDone) else WideOutlinedButton("Done", onDone)
        },
    )
}

private enum class Progress { DONE, NOW, LATER }

@Composable
private fun Stage(progress: Progress, title: String, detail: String) {
    val scheme = MaterialTheme.colorScheme
    Row(Modifier.semantics(mergeDescendants = true) { }, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        when (progress) {
            Progress.DONE -> Box(
                Modifier.size(28.dp).background(scheme.primary, CircleShape),
                contentAlignment = Alignment.Center,
            ) { Icon(FirlIcons.Check, contentDescription = "Done", Modifier.size(16.dp), tint = scheme.onPrimary) }
            Progress.NOW -> CircularProgressIndicator(
                Modifier.size(28.dp),
                strokeWidth = 3.dp,
                trackColor = scheme.primaryContainer,
            )
            Progress.LATER -> Box(Modifier.size(28.dp).border(2.dp, scheme.outlineVariant, CircleShape))
        }
        Column(Modifier.padding(top = 3.dp)) {
            val color = if (progress == Progress.LATER) scheme.onSurfaceVariant else scheme.onBackground
            Text(title, style = MaterialTheme.typography.titleSmall, color = color)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        }
    }
}

/** One step of meeting by touch: [end] stays at the bottom, and it scrolls where it doesn't fit. */
@Composable
private fun Step(
    step: MeetStep,
    content: @Composable ColumnScope.() -> Unit,
    end: @Composable ColumnScope.() -> Unit,
) = BoxWithConstraints(Modifier.fillMaxSize()) {
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = maxHeight)
            .padding(start = 24.dp, end = 24.dp, top = 18.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(
            Modifier.padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Steps(listOf("Touch phones", "Confirm", "Finish online"), step.ordinal)
            content()
        }
        Column(verticalArrangement = Arrangement.spacedBy(12.dp), content = end)
    }
}

@Composable
private fun Title(text: String) = Text(
    text,
    style = MaterialTheme.typography.headlineMedium,
    textAlign = TextAlign.Center,
    modifier = Modifier.semantics { heading() },
)

@Composable
private fun Explain(text: String) =
    Text(text, textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun TimeLeft(seconds: Int) = Text(
    "About $seconds s left",
    style = MaterialTheme.typography.bodySmall,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)

/** Dev only (ADR 0033): for phones without NFC and the phone tests. */
@Suppress("DEPRECATION") // LocalClipboardManager: its replacement needs Android types here.
@Composable
private fun Codes(
    ui: MeetState,
    model: MeetViewModel,
    scanner: QrScanner,
    onDone: () -> Unit,
    onTouch: (() -> Unit)?,
) {
    val scan = scanner.rememberScan(model::scanned)
    val clipboard = LocalClipboardManager.current
    val scroll = rememberScrollState()
    // What happened is at the top, also after using the buttons further down.
    LaunchedEffect(ui.status, ui.problem) {
        if (ui.status != null || ui.problem != null) scroll.animateScrollTo(0)
    }
    Column(
        Modifier.fillMaxSize().verticalScroll(scroll).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text("Take each other's code", style = MaterialTheme.typography.headlineSmall)
        ui.status?.let { Text(it, style = MaterialTheme.typography.titleMedium) }
        ui.secondsLeft?.let { Text("About $it s left. If both phones say this, start again on both.") }
        ProblemText(ui.problem)
        ui.myCode?.let { code ->
            // Hex reads the same in capitals, and QR codes pack those tighter:
            // fewer, bigger squares, easier to scan.
            QrCode(code.uppercase(), Modifier.fillMaxWidth())
            TextButton(onClick = { clipboard.setText(AnnotatedString(code)) }) { Text("Copy my code") }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Button(onClick = scan, enabled = !ui.busy) { Text("Scan their code") }
            OutlinedButton(onClick = onDone) { Text("Done") }
        }
        if (onTouch != null) TextButton(onClick = onTouch) { Text("Touch phones instead") }
        OutlinedTextField(
            value = ui.theirCode,
            onValueChange = model::theirCodeChanged,
            label = { Text("…or paste their code") },
            enabled = !ui.busy,
            modifier = Modifier.fillMaxWidth(),
        )
        Button(onClick = model::take, enabled = !ui.busy && ui.theirCode.isNotBlank()) { Text("Use code") }
    }
}
