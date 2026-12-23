package dev.firl.feature.onboarding

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.platform.PhotoPicker
import kotlinx.coroutines.Dispatchers

/**
 * The welcome on a new phone: a name, then recovery. [onWords] sets it up,
 * [onRecover] recovers an old account instead, [onDone] goes to the chats
 * (recovery later).
 */
@Composable
fun WelcomeScreen(
    model: WelcomeViewModel,
    photos: PhotoPicker,
    onWords: () -> Unit,
    onRecover: () -> Unit,
    onDone: () -> Unit,
    onLost: () -> Unit = {},
) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    LaunchedEffect(ui.done) { if (ui.done) onDone() }
    Column(Modifier.fillMaxSize()) {
        when (ui.step) {
            WelcomeStep.NAME -> FirlTopBar("Welcome", large = true)
            WelcomeStep.WORDS -> FirlTopBar("Recovery", onBack = model::back)
        }
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            when (ui.step) {
                WelcomeStep.NAME -> NameStep(ui, model, photos, onRecover, onLost)
                WelcomeStep.WORDS -> WordsStep(onWords, model::later)
            }
        }
    }
}

@Composable
private fun NameStep(
    ui: WelcomeState,
    model: WelcomeViewModel,
    photos: PhotoPicker,
    onRecover: () -> Unit,
    onLost: () -> Unit,
) {
    val pick = photos.rememberPick(model::photoPicked, model::photoFailed)
    Text(
        "firl is for people you've met in person: you add friends by touching phones.",
        style = MaterialTheme.typography.bodyLarge,
    )
    Text(
        "What's your name? When you meet someone, their phone gets your name and photo, " +
            "and nobody else's does. They can still call you something else.",
        style = MaterialTheme.typography.bodyLarge,
    )
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Avatar(ui.name.ifBlank { "?" }, size = 72.dp, photo = ui.photo)
        Column {
            TextButton(onClick = pick) { Text(if (ui.photo == null) "Add a photo" else "Change photo") }
            if (ui.photo != null) TextButton(onClick = model::removePhoto) { Text("No photo") }
        }
    }
    if (ui.photoProblem) ProblemText("That photo couldn't be read. Try another one.")
    OutlinedTextField(
        value = ui.name,
        onValueChange = model::nameChanged,
        label = { Text("Your name") },
        singleLine = true,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Done),
        modifier = Modifier.fillMaxWidth(),
    )
    WideButton("Next", model::next)
    WideOutlinedButton("Skip", model::skipName)
    TextButton(onClick = onLost) { Text("Lost your phone? Your recovery friends bring you back") }
    TextButton(onClick = onRecover) { Text("Recover with your words and friends") }
}

@Composable
private fun WordsStep(onWords: () -> Unit, onLater: () -> Unit) {
    Text(
        "If you lose this phone, six secret words and three of your friends bring your contacts and chats " +
            "back on a new one. Old messages don't come back.",
        style = MaterialTheme.typography.bodyLarge,
    )
    Text(
        "The words are shown once and firl doesn't keep them, so have paper and a pen ready. " +
            "Then you add your friends in person, on any day. Without the words, or without enough friends, " +
            "the account can't be brought back.",
        style = MaterialTheme.typography.bodyLarge,
    )
    WideButton("Set up recovery", onWords)
    WideOutlinedButton("Later", onLater)
    Text(
        "Later: in You, under Recovery.",
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}
