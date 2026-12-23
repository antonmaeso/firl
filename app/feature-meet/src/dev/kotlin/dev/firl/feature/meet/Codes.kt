package dev.firl.feature.meet

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.QrCode
import dev.firl.platform.QrScanner
import kotlinx.coroutines.Dispatchers

// The dev flavour's meeting by code. The hardware flavour has an empty
// Codes() instead, so a release APK holds none of this screen (ADR 0070).

/** Dev only (ADR 0033): for phones without NFC and the phone tests. */
@Suppress("DEPRECATION") // LocalClipboardManager: its replacement needs Android types here.
@Composable
internal fun Codes(
    model: MeetViewModel,
    scanner: QrScanner,
    onDone: () -> Unit,
    onTouch: (() -> Unit)?,
) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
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
            // Its label is the code itself, so the Maestro flows (e2e/) read
            // it as a camera would, on any computer. Dev only, as this screen.
            QrCode(code.uppercase(), Modifier.fillMaxWidth().semantics { contentDescription = code }.testTag("my-code"))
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
            modifier = Modifier.fillMaxWidth().testTag("their-code"),
        )
        Button(onClick = model::take, enabled = !ui.busy && ui.theirCode.isNotBlank()) { Text("Use code") }
    }
}
