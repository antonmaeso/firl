package dev.firl.designsystem

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/** The app's three main screens. */
enum class FirlTab(val title: String, internal val icon: ImageVector) {
    CHATS("Chats", tabIcon("Chats", "M4 5h16v11H9l-5 4z")),
    PEOPLE(
        "People",
        tabIcon(
            "People",
            "M12.5 8a3.5 3.5 0 1 1 -7 0a3.5 3.5 0 1 1 7 0z",
            "M3 20c0-3.3 2.7-6 6-6s6 2.7 6 6",
            "M19.5 9a2.5 2.5 0 1 1 -5 0a2.5 2.5 0 1 1 5 0z",
            "M16 14.2c2.8.3 5 2.6 5 5.8",
        ),
    ),
    YOU("You", tabIcon("You", "M16 8a4 4 0 1 1 -8 0a4 4 0 1 1 8 0z", "M4 20c0-4.4 3.6-8 8-8s8 3.6 8 8")),
}

/** The navy bar at the bottom that switches between [FirlTab]s. */
@Composable
fun FirlTabs(selected: FirlTab, onSelect: (FirlTab) -> Unit, modifier: Modifier = Modifier) {
    val colors = FirlTheme.colors
    Row(modifier.fillMaxWidth().background(colors.bar).selectableGroup()) {
        for (tab in FirlTab.entries) {
            val on = tab == selected
            val tint = if (on) colors.trim else colors.onBarMuted
            Column(
                Modifier.weight(1f).heightIn(min = 64.dp)
                    .selectable(selected = on, role = Role.Tab, onClick = { onSelect(tab) })
                    .padding(vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(
                    Modifier.size(width = 56.dp, height = 30.dp)
                        .background(if (on) colors.trim.copy(alpha = 0.2f) else Color.Transparent, CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Icon(tab.icon, contentDescription = null, Modifier.size(22.dp), tint = tint) }
                Text(tab.title, style = MaterialTheme.typography.labelMedium, color = tint)
            }
        }
    }
}

private fun tabIcon(name: String, vararg paths: String): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
        for (path in paths) {
            addPath(
                addPathNodes(path),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
    }.build()
