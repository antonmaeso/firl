package dev.firl.feature.recovery

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import kotlinx.coroutines.Dispatchers

/**
 * Sets up the recovery words: shows them once, then asks a few back.
 * Show it only on a screen no screenshot can take (`:app` does). [onDone]
 * once checked; [onBack] leaves (words not checked can be made again).
 */
@Composable
fun WordsScreen(model: WordsViewModel, onBack: () -> Unit, onDone: () -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Recovery words", onBack = onBack)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            when (ui.step) {
                WordsStep.MAKING -> CircularProgressIndicator()
                WordsStep.SHOWING -> Showing(ui, model)
                WordsStep.CHECKING -> Checking(ui, model)
                WordsStep.DONE -> Done(onDone)
                WordsStep.FAILED -> {
                    ProblemText(ui.problem)
                    WideOutlinedButton("Back", onBack)
                }
            }
        }
    }
}

@Composable
private fun Showing(ui: WordsState, model: WordsViewModel) {
    Text("Write these 24 words on paper, in this order.", style = MaterialTheme.typography.titleMedium)
    Text(
        "They're shown only now: firl doesn't keep them. Don't photograph them or keep them on a phone " +
            "or computer. Anyone with them can take over your identity.",
        style = MaterialTheme.typography.bodyMedium,
    )
    WordGrid(ui.words)
    WideButton("I wrote them down", model::wroteThemDown)
}

@Composable
private fun Checking(ui: WordsState, model: WordsViewModel) {
    val n = ui.askingFor ?: return
    Text("Check you saved them", style = MaterialTheme.typography.titleMedium)
    Text(
        "Look at your paper: which is word $n? (${ui.answered + 1} of ${ui.asking.size})",
        style = MaterialTheme.typography.bodyLarge,
    )
    OutlinedTextField(
        value = ui.answer,
        onValueChange = model::answerChanged,
        label = { Text("Word $n") },
        singleLine = true,
        isError = ui.wrong,
        // A password keyboard learns nothing and suggests nothing.
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.None,
            autoCorrectEnabled = false,
            keyboardType = KeyboardType.Password,
            imeAction = ImeAction.Done,
        ),
        keyboardActions = KeyboardActions(onDone = { model.check() }),
        modifier = Modifier.fillMaxWidth(),
    )
    if (ui.wrong) ProblemText("That isn't word $n. Look at your paper again")
    WideButton("Check", model::check)
    TextButton(onClick = model::seeAgain) { Text("See the words again") }
}

@Composable
private fun Done(onDone: () -> Unit) {
    Text("Recovery is set up", style = MaterialTheme.typography.titleMedium)
    Text(
        "Keep your paper somewhere safe. If you lose this phone, open firl on a new one and choose Recover.",
        style = MaterialTheme.typography.bodyLarge,
    )
    WideButton("Done", onDone)
}
