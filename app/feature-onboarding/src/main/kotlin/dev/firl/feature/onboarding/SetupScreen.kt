package dev.firl.feature.onboarding

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import kotlinx.coroutines.Dispatchers

/** First screen: which relay to use. Calls [onReady] once the phone is open, with where to go. */
@Composable
fun SetupScreen(model: SetupViewModel, onReady: (AfterSetup) -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    LaunchedEffect(ui.ready) { if (ui.ready) onReady(ui.next) }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("firl", subtitle = "Dev build", large = true)
        Column(
            Modifier.fillMaxSize().padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                "Test keys, not for real use. Phones reach each other through a relay. Leave it as it is, or type your own.",
                style = MaterialTheme.typography.bodyLarge,
            )
            OutlinedTextField(
                value = ui.relayUrl,
                onValueChange = model::relayChanged,
                label = { Text("Relay, e.g. http://192.168.1.50:3340") },
                singleLine = true,
                enabled = !ui.opening,
                modifier = Modifier.fillMaxWidth(),
            )
            if (ui.opening) {
                CircularProgressIndicator()
            } else {
                Button(onClick = model::open) { Text("Start") }
            }
            ProblemText(ui.problem)
        }
    }
}
