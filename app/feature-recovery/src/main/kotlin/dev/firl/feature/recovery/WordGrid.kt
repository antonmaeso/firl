package dev.firl.feature.recovery

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

/**
 * Recovery words, numbered, three to a row. [onTap] (if given) is called
 * with a word's index; [highlight] marks one.
 */
@Composable
internal fun WordGrid(words: List<String>, highlight: Int? = null, onTap: ((Int) -> Unit)? = null) =
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        words.withIndex().chunked(3).forEach { row ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { (i, word) -> WordChip(i, word, i == highlight, onTap, Modifier.weight(1f)) }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }

@Composable
private fun WordChip(index: Int, word: String, marked: Boolean, onTap: ((Int) -> Unit)?, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        modifier.then(if (onTap != null) Modifier.clickable { onTap(index) } else Modifier),
        shape = MaterialTheme.shapes.small,
        color = if (marked) scheme.primaryContainer else scheme.surfaceBright,
        border = BorderStroke(1.dp, if (marked) scheme.primary else scheme.outlineVariant),
    ) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 10.dp)) {
            Text(
                "${index + 1}",
                Modifier.width(22.dp),
                style = MaterialTheme.typography.labelMedium,
                color = scheme.onSurfaceVariant,
            )
            Text(word, Modifier.testTag("word-${index + 1}"), style = MaterialTheme.typography.bodyLarge)
        }
    }
}
