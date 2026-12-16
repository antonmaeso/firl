package dev.firl.feature.recovery

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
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
 * "Lost phone? Recover": the 24 words, typed one by one, then the core
 * starts the recovery. Show it only on a screen no screenshot can take
 * (`:app` does). [onDone] once it started.
 */
@Composable
fun RecoverScreen(model: RecoverViewModel, onBack: () -> Unit, onDone: () -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Recover", onBack = onBack)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            when {
                !ui.checked -> CircularProgressIndicator()
                ui.started -> Started(onDone)
                !ui.allowed -> NotHere(onBack)
                else -> Typing(ui, model)
            }
        }
    }
}

@Composable
private fun NotHere(onBack: () -> Unit) {
    Text(
        "Recover on a new phone. This one already has friends or chats of its own, and they would be lost.",
        style = MaterialTheme.typography.bodyLarge,
    )
    WideOutlinedButton("Back", onBack)
}

@Composable
private fun Started(onDone: () -> Unit) {
    Text("Recovering", style = MaterialTheme.typography.titleMedium)
    Text(
        "Your friends' phones will find this one as they come online, one by one, and your chats come back " +
            "with them. Old messages don't: you start fresh. Keep firl open for a while; it also looks in the background.",
        style = MaterialTheme.typography.bodyLarge,
    )
    WideButton("Done", onDone)
}

@Composable
private fun Typing(ui: RecoverState, model: RecoverViewModel) {
    Text(
        if (ui.resuming) {
            "firl was closed before any friend found this phone. Type your 24 words again so they can."
        } else {
            "Type your 24 recovery words in order. Each is checked as you finish it with a space."
        },
        style = MaterialTheme.typography.bodyLarge,
    )
    if (ui.words.isNotEmpty()) {
        WordGrid(ui.words, highlight = ui.editing, onTap = model::edit)
        Text(
            "Tap a word to change it.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    LaunchedEffect(ui.asksForWord) {
        if (!ui.asksForWord) {
            focus.clearFocus()
            keyboard?.hide()
        }
    }
    if (ui.asksForWord) {
        OutlinedTextField(
            value = ui.typing,
            onValueChange = model::typed,
            label = { Text("Word ${ui.wordNumber}") },
            singleLine = true,
            isError = ui.problem != null,
            // A password keyboard learns nothing and suggests nothing.
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Password,
                imeAction = ImeAction.Next,
            ),
            keyboardActions = KeyboardActions(onNext = { model.finishWord() }),
            modifier = Modifier.fillMaxWidth(),
        )
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            when (ui.addsUp) {
                null -> "${ui.words.size} of 24 words"
                true -> "All 24 words add up"
                false -> "The words don't add up: one is wrong or out of place. Tap it to change it"
            },
            Modifier.weight(1f),
            style = MaterialTheme.typography.bodyMedium,
            color = if (ui.addsUp == false) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (ui.words.isNotEmpty() || ui.editing != null) TextButton(onClick = model::undo) { Text("Undo") }
    }
    ProblemText(ui.problem)
    if (ui.recovering) CircularProgressIndicator() else if (ui.canRecover) WideButton("Start recovering", model::recover)
}
