package dev.firl.feature.meet

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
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
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.QrCode
import dev.firl.designsystem.TouchPicture
import dev.firl.platform.PhoneTouch
import dev.firl.platform.QrScanner
import dev.firl.platform.TouchState

/** Touch phones and confirm. Codes (QR or pasted) are one tap away, or shown when there is no NFC. */
@Composable
fun MeetScreen(model: MeetViewModel, scanner: QrScanner, phoneTouch: PhoneTouch, onDone: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    val touch = phoneTouch.rememberTouch(model::codeForTouch, model::touched, model::touchFailed)
    var codes by rememberSaveable { mutableStateOf(false) }
    val buzz = LocalHapticFeedback.current
    LaunchedEffect(ui.confirm) {
        if (ui.confirm != null) buzz.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    val asked = ui.confirm
    when {
        asked != null -> Confirm(asked.name, ui, model)
        codes || touch == TouchState.MISSING -> Codes(
            ui, model, scanner, onDone,
            onTouch = { codes = false }.takeIf { touch != TouchState.MISSING },
        )
        else -> Touch(ui, touch, onCodes = { codes = true }, onDone)
    }
}

@Composable
private fun Touch(ui: MeetState, touch: TouchState, onCodes: () -> Unit, onDone: () -> Unit) = Centred {
    TouchPicture(Modifier.fillMaxWidth().height(200.dp))
    val status = ui.status
    if (status != null) {
        Text(status, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
        ui.secondsLeft?.let { Text("About $it s left.") }
    } else if (touch == TouchState.READY) {
        Text("Touch phones to meet", style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
        Text("Hold them back to back and keep still until both phones ask.", textAlign = TextAlign.Center)
    } else {
        Text("NFC is off", style = MaterialTheme.typography.headlineMedium)
        Text("Switch it on in the phone's settings to meet by touching phones.", textAlign = TextAlign.Center)
    }
    ProblemText(ui.problem)
    OutlinedButton(onClick = onDone) { Text("Done") }
    TextButton(onClick = onCodes) { Text("Use a code instead") }
}

@Composable
private fun Confirm(name: String, ui: MeetState, model: MeetViewModel) = Centred {
    Text("Is this $name?", style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
    Text(
        "Their phone must say that name is theirs. On this one, you are ${ui.myName}.",
        textAlign = TextAlign.Center,
    )
    Button(onClick = model::confirm) { Text("Confirm") }
    OutlinedButton(onClick = model::notThem) { Text("Not them") }
    ui.secondsLeft?.let { Text("About $it s left.") }
}

@Composable
private fun Centred(content: @Composable ColumnScope.() -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
    verticalArrangement = Arrangement.spacedBy(20.dp, Alignment.CenterVertically),
    horizontalAlignment = Alignment.CenterHorizontally,
    content = content,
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
        Text("Take each other's code", style = MaterialTheme.typography.headlineMedium)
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
