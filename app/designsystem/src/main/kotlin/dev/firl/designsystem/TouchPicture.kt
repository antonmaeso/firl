package dev.firl.designsystem

import androidx.compose.foundation.Canvas
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke

/** Two phones back to back, seen from the side, with waves between them. Still, not animated. */
@Composable
fun TouchPicture(modifier: Modifier = Modifier) {
    val phone = MaterialTheme.colorScheme.primary
    val wave = MaterialTheme.colorScheme.tertiary
    Canvas(modifier) {
        val tall = size.height * 0.9f
        val thick = tall * 0.13f
        val gap = tall * 0.62f
        val top = (size.height - tall) / 2
        val middle = size.width / 2
        for (x in listOf(middle - gap / 2 - thick, middle + gap / 2)) {
            drawRoundRect(phone, Offset(x, top), Size(thick, tall), CornerRadius(thick / 2))
        }
        for (i in 1..3) {
            val r = gap * 0.14f * i
            val line = Stroke(width = thick * 0.22f)
            for (start in listOf(-40f, 140f)) {
                drawArc(wave, start, 80f, false, Offset(middle - r, size.height / 2 - r), Size(2 * r, 2 * r), style = line)
            }
        }
    }
}
