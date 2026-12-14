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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp

private val MineShape = RoundedCornerShape(18.dp, 18.dp, 6.dp, 18.dp)
private val TheirsShape = RoundedCornerShape(18.dp, 18.dp, 18.dp, 6.dp)

/** How far one of my messages got, as its bubble shows it. */
enum class BubbleTone {
    /** Theirs, or mine and every phone has it: maroon. */
    PLAIN,

    /** Mine, and no other phone has it yet (queued, or everyone away): gold. */
    WAITING,

    /** Mine, and only some phones have it: maroon with a gold edge. */
    PARTLY,

    /** Mine, and the chat refused it: paper with a red edge. */
    NOT_SENT,
}

/** The colours of a bubble: background, text, small text, edge. */
private data class BubbleColors(val back: Color, val text: Color, val muted: Color, val edge: BorderStroke?)

@Composable
private fun bubbleColors(mine: Boolean, tone: BubbleTone): BubbleColors {
    val c = FirlTheme.colors
    val error = MaterialTheme.colorScheme.error
    return when {
        !mine -> BubbleColors(c.theirs, c.onTheirs, c.onTheirsMuted, BorderStroke(1.dp, c.theirsEdge))
        tone == BubbleTone.WAITING -> BubbleColors(c.waiting, c.onWaiting, c.onWaitingMuted, BorderStroke(1.5.dp, c.waitingEdge))
        tone == BubbleTone.PARTLY -> BubbleColors(c.mine, c.onMine, c.onMineMuted, BorderStroke(2.dp, c.waitingEdge))
        tone == BubbleTone.NOT_SENT -> BubbleColors(c.theirs, c.onTheirs, error, BorderStroke(1.5.dp, error))
        else -> BubbleColors(c.mine, c.onMine, c.onMineMuted, null)
    }
}

/**
 * One message: maroon with white text when it's [mine], paper with a thin
 * edge when it's theirs. [tone] colours my messages by how far they got
 * (gold: no other phone has it yet). [author] shows above their text (in
 * groups). A null [text] is a message still waiting for its key. [footer]
 * is small, at the end: when it was written, and how far it got.
 * [onClick], if given, makes the bubble tappable (e.g. to see who has it).
 */
@Composable
fun MessageBubble(
    text: String?,
    mine: Boolean,
    modifier: Modifier = Modifier,
    author: String? = null,
    footer: String? = null,
    tone: BubbleTone = BubbleTone.PLAIN,
    onClick: (() -> Unit)? = null,
) {
    val colors = bubbleColors(mine, tone)
    val shape = if (mine) MineShape else TheirsShape
    val content: @Composable () -> Unit = {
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
                    color = colors.muted,
                )
            }
            if (!footer.isNullOrEmpty()) {
                Text(
                    footer,
                    Modifier.align(Alignment.End).padding(top = 2.dp),
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.muted,
                )
            }
        }
    }
    val sized = modifier.widthIn(max = 300.dp)
    if (onClick != null) {
        Surface(
            onClick = onClick,
            modifier = sized,
            shape = shape,
            color = colors.back,
            contentColor = colors.text,
            border = colors.edge,
            content = content,
        )
    } else {
        Surface(
            modifier = sized,
            shape = shape,
            color = colors.back,
            contentColor = colors.text,
            border = colors.edge,
            content = content,
        )
    }
}
