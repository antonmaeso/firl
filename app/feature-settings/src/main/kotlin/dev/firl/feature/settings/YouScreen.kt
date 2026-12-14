package dev.firl.feature.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText

/** This phone's owner, and the settings there are so far. */
@Composable
fun YouScreen(model: YouViewModel, onMeet: () -> Unit, onPeople: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    LaunchedEffect(Unit) { model.refresh() }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("You", large = true)
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            ProblemText(ui.problem, Modifier.padding(horizontal = 20.dp, vertical = 12.dp))
            Surface(
                Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 16.dp),
                shape = MaterialTheme.shapes.medium,
                color = MaterialTheme.colorScheme.surfaceBright,
                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            ) {
                Row(
                    Modifier.padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Avatar(ui.name)
                    Column {
                        Text(ui.name, style = MaterialTheme.typography.titleLarge)
                        Quiet("What others see until people have names")
                    }
                }
            }
            Group("Friends") {
                Entry("Meet someone", "Touch phones with a friend", onMeet)
                Entry("Everyone met", if (ui.met == 1) "1 person" else "${ui.met} people", onPeople)
            }
            Group("Dev build") {
                Entry("Relay", "${ui.relay ?: "none"} · release builds use firl's own")
                Entry("Test keys", "Not for real use: they aren't in the phone's secure chip yet")
            }
        }
    }
}

@Composable
private fun Group(title: String, entries: @Composable ColumnScope.() -> Unit) = Column {
    Text(
        title,
        Modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 4.dp).semantics { heading() },
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    entries()
}

@Composable
private fun Entry(title: String, detail: String, onClick: (() -> Unit)? = null) = Column(
    Modifier.fillMaxWidth()
        .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
        .padding(horizontal = 20.dp, vertical = 12.dp),
) {
    Text(title, style = MaterialTheme.typography.titleMedium)
    Quiet(detail)
}

@Composable
private fun Quiet(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
