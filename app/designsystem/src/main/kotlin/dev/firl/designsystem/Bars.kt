package dev.firl.designsystem

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * The app's frame: the bar colour behind the status and navigation bars, the
 * paper inside. Screens start with a [FirlTopBar].
 */
@Composable
fun FirlFrame(content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().background(FirlTheme.colors.bar)) {
        Box(
            Modifier.safeDrawingPadding().fillMaxSize().background(MaterialTheme.colorScheme.background),
        ) {
            CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) { content() }
        }
    }
}

/**
 * A screen's title on a navy bar with a gold line under it. [large] is for a
 * top-level screen (a big serif title); otherwise [onBack], when given, shows
 * a back arrow. [actions] sit at the end, in the bar's colours.
 */
@Composable
fun FirlTopBar(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    large: Boolean = false,
    onBack: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val colors = FirlTheme.colors
    Column(modifier.fillMaxWidth().background(colors.bar)) {
        CompositionLocalProvider(LocalContentColor provides colors.onBar) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(
                    start = if (onBack != null) 4.dp else 20.dp,
                    end = 8.dp,
                    top = if (large) 12.dp else 0.dp,
                    bottom = if (large) 8.dp else 0.dp,
                ),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (onBack != null) {
                    IconButton(onClick = onBack) { Icon(BackArrow, contentDescription = "Back") }
                }
                Column(Modifier.weight(1f).padding(start = if (onBack != null) 4.dp else 0.dp)) {
                    Text(
                        title,
                        style = if (large) MaterialTheme.typography.headlineLarge else MaterialTheme.typography.titleLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.semantics { heading() },
                    )
                    if (subtitle != null) {
                        Text(
                            subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.onBarMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                actions()
            }
        }
        Spacer(Modifier.fillMaxWidth().height(3.dp).background(colors.trim))
    }
}

/** A pill-shaped action for a navy bar: outlined in gold, text in the bar's colour. */
@Composable
fun BarAction(text: String, onClick: () -> Unit, enabled: Boolean = true) {
    OutlinedButton(
        onClick = onClick,
        enabled = enabled,
        border = BorderStroke(1.dp, FirlTheme.colors.trim),
        colors = ButtonDefaults.outlinedButtonColors(
            contentColor = FirlTheme.colors.onBar,
            disabledContentColor = FirlTheme.colors.onBarMuted,
        ),
    ) { Text(text) }
}

/** A chevron pointing back, drawn in the current content colour. */
val BackArrow: ImageVector = ImageVector.Builder("BackArrow", 24.dp, 24.dp, 24f, 24f).apply {
    path(
        stroke = SolidColor(Color.Black),
        strokeLineWidth = 2f,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ) {
        moveTo(15f, 18f)
        lineTo(9f, 12f)
        lineTo(15f, 6f)
    }
}.build()
