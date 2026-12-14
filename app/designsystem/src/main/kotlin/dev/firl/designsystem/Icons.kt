package dev.firl.designsystem

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** An icon drawn as lines on a 24 x 24 grid, in the current content colour. */
private fun lines(name: String, width: Float, vararg paths: String): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
        for (path in paths) {
            addPath(
                addPathNodes(path),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = width,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
    }.build()

/** The mockups' line icons that screens share. */
object FirlIcons {
    /** A chevron pointing back. */
    val Back = lines("Back", 2f, "M15 18l-6-6 6-6")

    /** Done. */
    val Check = lines("Check", 2.2f, "M5 12l5 5 9-10")

    /** A phone with waves: meeting by touch. */
    val Touch = lines(
        "Touch", 1.8f,
        "M6 8.5a5 5 0 0 1 0 7M9.5 6a9 9 0 0 1 0 12M13 4a12 12 0 0 1 0 16",
        "M17.5 5h2a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1 -1.5 1.5h-2a1.5 1.5 0 0 1 -1.5 -1.5v-11a1.5 1.5 0 0 1 1.5 -1.5z",
    )

    /** What goes over the internet. */
    val Online = lines(
        "Online", 1.8f,
        "M5.5 4h13a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1 -1.5 1.5h-13a1.5 1.5 0 0 1 -1.5 -1.5v-3a1.5 1.5 0 0 1 1.5 -1.5z",
        "M5.5 14h13a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1 -1.5 1.5h-13a1.5 1.5 0 0 1 -1.5 -1.5v-3a1.5 1.5 0 0 1 1.5 -1.5z",
        "M8 7h.01M8 17h.01",
    )

    /** A QR code. */
    val Code = lines(
        "Code", 1.8f,
        "M4 4h6v6h-6zM14 4h6v6h-6zM4 14h6v6h-6z",
        "M14 14h2v2h-2zM18 18h2v2h-2zM14 18h2",
    )

    /** Test keys: the dev build. */
    val Key = lines("Key", 1.8f, "M12 12a4 4 0 1 1 -8 0a4 4 0 1 1 8 0z", "M12 12h9M18 12v3M21 12v2")
}
