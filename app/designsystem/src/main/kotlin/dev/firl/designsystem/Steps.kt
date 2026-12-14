package dev.firl.designsystem

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** Where someone is in [names]: the steps up to [at] (from 0) are coloured. */
@Composable
fun Steps(names: List<String>, at: Int, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.fillMaxWidth().clearAndSetSemantics {
            contentDescription = "Step ${at + 1} of ${names.size}: ${names[at]}"
        },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        names.forEachIndexed { i, name ->
            val reached = i <= at
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Spacer(
                    Modifier.fillMaxWidth().height(4.dp)
                        .background(if (reached) scheme.primary else scheme.outlineVariant, CircleShape),
                )
                Text(
                    name,
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = if (i == at) FontWeight.SemiBold else null,
                    color = if (reached) scheme.primary else scheme.onSurfaceVariant,
                )
            }
        }
    }
}
