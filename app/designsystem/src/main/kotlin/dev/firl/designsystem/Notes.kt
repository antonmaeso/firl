package dev.firl.designsystem

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/** A quiet explanation in a card, with a small icon. */
@Composable
fun NoteCard(text: String, icon: ImageVector, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.fillMaxWidth()
            .background(scheme.surfaceBright, MaterialTheme.shapes.small)
            .border(1.dp, scheme.outlineVariant, MaterialTheme.shapes.small)
            .padding(horizontal = 14.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(icon, contentDescription = null, Modifier.size(18.dp), tint = scheme.primary)
        Text(text, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
    }
}

/** Something only the dev build does or lacks, in gold. */
@Composable
fun DevNote(text: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.fillMaxWidth()
            .background(scheme.tertiaryContainer, MaterialTheme.shapes.small)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(FirlIcons.Key, contentDescription = null, Modifier.size(14.dp), tint = scheme.onTertiaryContainer)
        Text(text, style = MaterialTheme.typography.labelMedium, color = scheme.onTertiaryContainer)
    }
}

/** A small pill that says how something is. */
@Composable
fun StatusChip(text: String, icon: ImageVector, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.heightIn(min = 28.dp).background(scheme.primaryContainer, CircleShape)
            .padding(horizontal = 12.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, Modifier.size(16.dp), tint = scheme.onPrimaryContainer)
        Text(text, style = MaterialTheme.typography.bodySmall, color = scheme.onPrimaryContainer)
    }
}

/**
 * A [StatusChip] that is also a switch: tapping anywhere on it flips
 * [checked]. [label] names what the switch turns on, e.g. "Bluetooth";
 * [text], if any, says what is on now.
 */
@Composable
fun ToggleChip(
    text: String?,
    icon: ImageVector,
    label: String,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    Row(
        modifier.heightIn(min = 48.dp).background(scheme.primaryContainer, CircleShape)
            .toggleable(value = checked, role = Role.Switch, onValueChange = onChange)
            .padding(start = 12.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, Modifier.size(16.dp), tint = scheme.onPrimaryContainer)
        if (text != null) Text(text, style = MaterialTheme.typography.bodySmall, color = scheme.onPrimaryContainer)
        Text(label, style = MaterialTheme.typography.labelMedium, color = scheme.onPrimaryContainer)
        // The row handles the tap and reads as one switch to screen readers.
        Switch(checked = checked, onCheckedChange = null)
    }
}

/** The main thing to do on a screen, across its full width. */
@Composable
fun WideButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, icon: ImageVector? = null) {
    Button(onClick, modifier.fillMaxWidth().heightIn(min = 52.dp)) {
        if (icon != null) Icon(icon, contentDescription = null, Modifier.padding(end = 8.dp).size(20.dp))
        Text(text)
    }
}

/** The other choice, outlined. [color] is its text's. */
@Composable
fun WideOutlinedButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color = MaterialTheme.colorScheme.primary,
) {
    OutlinedButton(
        onClick,
        modifier.fillMaxWidth().heightIn(min = 52.dp),
        border = BorderStroke(1.5.dp, color),
        colors = ButtonDefaults.outlinedButtonColors(
            containerColor = MaterialTheme.colorScheme.surfaceBright,
            contentColor = color,
        ),
    ) { Text(text) }
}
