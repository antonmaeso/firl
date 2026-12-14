package dev.firl.designsystem

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp

private val MineShape = RoundedCornerShape(18.dp, 18.dp, 6.dp, 18.dp)
private val TheirsShape = RoundedCornerShape(18.dp, 18.dp, 18.dp, 6.dp)

/**
 * One message: maroon with white text when it's [mine], paper with a thin
 * edge when it's theirs. [author] shows above their text (in groups).
 * A null [text] is a message still waiting for its key. [footer] is small,
 * at the end: when it was written.
 */
@Composable
fun MessageBubble(
    text: String?,
    mine: Boolean,
    modifier: Modifier = Modifier,
    author: String? = null,
    footer: String? = null,
) {
    val colors = FirlTheme.colors
    Surface(
        modifier = modifier.widthIn(max = 300.dp),
        shape = if (mine) MineShape else TheirsShape,
        color = if (mine) colors.mine else colors.theirs,
        contentColor = if (mine) colors.onMine else colors.onTheirs,
        border = if (mine) null else BorderStroke(1.dp, colors.theirsEdge),
    ) {
        Column(Modifier.padding(start = 13.dp, end = 13.dp, top = 8.dp, bottom = 8.dp)) {
            if (author != null && !mine) {
                Text(author, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
            }
            if (text != null) {
                Text(text, style = MaterialTheme.typography.bodyLarge)
            } else {
                Text(
                    "Locked: waiting for its key",
                    style = MaterialTheme.typography.bodyMedium,
                    fontStyle = FontStyle.Italic,
                    color = if (mine) colors.onMineMuted else colors.onTheirsMuted,
                )
            }
            if (footer != null) {
                Text(
                    footer,
                    Modifier.align(Alignment.End).padding(top = 2.dp),
                    style = MaterialTheme.typography.labelSmall,
                    color = if (mine) colors.onMineMuted else colors.onTheirsMuted,
                )
            }
        }
    }
}
