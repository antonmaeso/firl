package dev.firl.feature.groups

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.ProblemText

/** Choose people and a name; [onCreated] opens the new chat. */
@Composable
fun NewGroupScreen(model: NewGroupViewModel, onCreated: (chatId: String) -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    LaunchedEffect(ui.createdId) { ui.createdId?.let(onCreated) }
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("New chat", style = MaterialTheme.typography.headlineMedium)
        Text("Everyone in a chat must have met everyone else in person.", style = MaterialTheme.typography.bodySmall)
        OutlinedTextField(
            value = ui.name,
            onValueChange = model::nameChanged,
            label = { Text("Name (optional)") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
            items(ui.contacts, key = { it.id }) { person ->
                Row(
                    Modifier.fillMaxWidth().clickable { model.toggle(person.id) }.padding(vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(checked = person.id in ui.chosen, onCheckedChange = { model.toggle(person.id) })
                    Text(person.name)
                }
            }
        }
        ProblemText(ui.problem)
        if (ui.creating) {
            CircularProgressIndicator()
        } else {
            Button(onClick = model::create, enabled = ui.chosen.isNotEmpty()) { Text("Start chat") }
        }
    }
}
