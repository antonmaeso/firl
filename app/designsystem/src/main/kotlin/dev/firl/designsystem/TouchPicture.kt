package dev.firl.designsystem

import androidx.compose.foundation.Canvas
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate

// Measured in the mockup, in a box of 260 x 210.
private const val HIGH = 210f
private val Rings = listOf(34f to 0.9f, 58f to 0.55f, 84f to 0.25f) // radius, opacity

/** Two phones leaning together, with rings behind them. Still, not animated. Decorative. */
@Composable
fun TouchPicture(modifier: Modifier = Modifier) {
    val ring = MaterialTheme.colorScheme.primary
    val edge = MaterialTheme.colorScheme.onBackground
    val one = MaterialTheme.colorScheme.surfaceBright
    val other = MaterialTheme.colorScheme.primaryContainer
    Canvas(modifier) {
        val u = size.height / HIGH
        val middle = Offset(size.width / 2, 104f * u)
        for ((radius, opacity) in Rings) {
            drawCircle(ring, radius * u, middle, alpha = opacity, style = Stroke(2f * u))
        }
        val phone = Size(89f * u, 165f * u)
        val round = CornerRadius(19f * u)
        for ((x, lean, fill) in listOf(Triple(-32f, -10f, one), Triple(32f, 10f, other))) {
            val centre = middle + Offset(x * u, 0f)
            val corner = centre - Offset(phone.width / 2, phone.height / 2)
            rotate(lean, centre) {
                drawRoundRect(fill, corner, phone, round)
                drawRoundRect(edge, corner, phone, round, style = Stroke(3f * u))
            }
        }
    }
}
