package dev.firl.feature.recovery

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideButton
import dev.firl.domain.Person
import kotlinx.coroutines.Dispatchers

/**
 * "Recovery friends" (Three Amigos, ADR 0063): the friends who vouch for
 * this phone's owner, in person, if they lose it. [onDone] once saved.
 */
@Composable
fun FriendsScreen(model: FriendsViewModel, onBack: () -> Unit, onDone: () -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    LaunchedEffect(ui.saved) { if (ui.saved) onDone() }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Recovery friends", onBack = onBack)
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                "If you lose this phone, these friends bring you back: meet them with your new phone, " +
                    "and when enough of them vouch for you, your contacts and chats follow two days later.",
                style = MaterialTheme.typography.bodyLarge,
            )
            Text(
                "Choose at least 3 people you'd find in person. More than half of them must vouch.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (ui.current.isNotEmpty()) {
                Text(
                    "A change counts two days after you make it, so someone holding your phone can't " +
                        "swap in their own friends.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (ui.contacts.size < FriendsState.MIN_FRIENDS) {
                Text("Meet at least 3 people first.", color = MaterialTheme.colorScheme.error)
            }
            for (p in ui.contacts) PersonTick(p, p.id in ui.chosen) { model.toggle(p.id) }
            if (ui.needsWords) {
                OutlinedTextField(
                    value = ui.words,
                    onValueChange = model::wordsChanged,
                    label = { Text("Your 24 recovery words") },
                    supportingText = { Text("They stay valid. firl doesn't keep them.") },
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.None,
                        autoCorrectEnabled = false,
                        keyboardType = KeyboardType.Password,
                    ),
                    modifier = Modifier.fillMaxWidth().testTag("friends-words"),
                )
            }
            ProblemText(ui.problem)
        }
        Column(Modifier.padding(20.dp)) {
            val n = ui.chosen.size
            WideButton(if (n < FriendsState.MIN_FRIENDS) "Choose ${FriendsState.MIN_FRIENDS - n} more" else "Save $n friends", {
                if (ui.canSave) model.save()
            })
        }
    }
}

/** A person with a tick box. */
@Composable
internal fun PersonTick(person: Person, ticked: Boolean, detail: String? = null, onToggle: () -> Unit) = Row(
    Modifier.fillMaxWidth()
        .toggleable(value = ticked, role = Role.Checkbox, onValueChange = { onToggle() })
        .padding(vertical = 4.dp)
        .testTag("tick-${person.name}"),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
) {
    Checkbox(checked = ticked, onCheckedChange = null)
    Column {
        Text(person.name, style = MaterialTheme.typography.titleMedium)
        if (detail != null) {
            Text(detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
