package dev.firl.feature.onboarding

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import kotlinx.coroutines.Dispatchers

/**
 * First screen: just firl starting. Only if opening fails, or the build has
 * no relay of its own, does it ask anything. Calls [onReady] once the phone
 * is open, with where to go.
 */
@Composable
fun SetupScreen(model: SetupViewModel, onReady: (AfterSetup) -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    LaunchedEffect(ui.ready) { if (ui.ready) onReady(ui.next) }
    when {
        ui.starting -> Starting()
        ui.asksRelay -> AskRelay(ui, model::relayChanged, model::open)
        else -> Failed(ui.problem, model::open, model::changeRelay)
    }
}

@Composable
private fun Starting() = Column(
    Modifier.fillMaxSize(),
    verticalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterVertically),
    horizontalAlignment = Alignment.CenterHorizontally,
) {
    Text("firl", style = MaterialTheme.typography.displayMedium)
    CircularProgressIndicator()
}

@Composable
private fun Failed(problem: String?, onRetry: () -> Unit, onChangeRelay: () -> Unit) = Page {
    ProblemText(problem)
    Button(onRetry) { Text("Try again") }
    TextButton(onChangeRelay) { Text("Use another relay") }
}

@Composable
private fun AskRelay(ui: SetupState, onChange: (String) -> Unit, onStart: () -> Unit) = Page {
    Text(
        "Phones reach each other through a relay. Type the address of the one to use.",
        style = MaterialTheme.typography.bodyLarge,
    )
    OutlinedTextField(
        value = ui.relayUrl,
        onValueChange = onChange,
        label = { Text("Relay, e.g. http://192.168.1.50:3340") },
        singleLine = true,
        modifier = Modifier.fillMaxWidth(),
    )
    Button(onStart) { Text("Start") }
    ProblemText(ui.problem)
}

@Composable
private fun Page(content: @Composable ColumnScope.() -> Unit) = Column(Modifier.fillMaxSize()) {
    FirlTopBar("firl", large = true)
    Column(Modifier.fillMaxSize().padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp), content = content)
}
