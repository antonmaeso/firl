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
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.QrCode
import dev.firl.platform.QrScanner

/** Show this phone's code, take theirs by camera or paste. */
@Suppress("DEPRECATION") // LocalClipboardManager: its replacement needs Android types here.
@Composable
fun MeetScreen(model: MeetViewModel, scanner: QrScanner, onDone: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    val scan = scanner.rememberScan(model::scanned)
    val clipboard = LocalClipboardManager.current
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text("Meet someone", style = MaterialTheme.typography.headlineMedium)
        Text("Together, in person: each phone takes the other's code.")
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
        OutlinedTextField(
            value = ui.theirCode,
            onValueChange = model::theirCodeChanged,
            label = { Text("…or paste their code") },
            enabled = !ui.busy,
            modifier = Modifier.fillMaxWidth(),
        )
        Button(onClick = model::take, enabled = !ui.busy && ui.theirCode.isNotBlank()) { Text("Use code") }
        ui.status?.let { Text(it, style = MaterialTheme.typography.titleMedium) }
        ui.secondsLeft?.let { Text("About $it s left. If both phones say this, take each other's code again.") }
        ProblemText(ui.problem)
    }
}
