package dev.firl.designsystem

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.pow

/** Text in both schemes stays readable: WCAG AA, 4.5:1 for text. */
class ContrastTest {
    private fun channel(c: Float) = if (c <= 0.04045f) c / 12.92 else ((c + 0.055) / 1.055).pow(2.4)

    private fun luminance(c: Color) = 0.2126 * channel(c.red) + 0.7152 * channel(c.green) + 0.0722 * channel(c.blue)

    private fun contrast(a: Color, b: Color): Double {
        val (dark, light) = listOf(luminance(a), luminance(b)).sorted()
        return (light + 0.05) / (dark + 0.05)
    }

    private fun pairs(s: ColorScheme, f: FirlColors) = mapOf(
        "onPrimary/primary" to (s.onPrimary to s.primary),
        "onPrimaryContainer/primaryContainer" to (s.onPrimaryContainer to s.primaryContainer),
        "onSecondary/secondary" to (s.onSecondary to s.secondary),
        "onTertiaryContainer/tertiaryContainer (dev note)" to (s.onTertiaryContainer to s.tertiaryContainer),
        "onSurfaceVariant/surfaceBright (note card)" to (s.onSurfaceVariant to s.surfaceBright),
        "primary/surfaceBright (outlined button)" to (s.primary to s.surfaceBright),
        "error/surfaceBright (Not them)" to (s.error to s.surfaceBright),
        "onTertiary/tertiary" to (s.onTertiary to s.tertiary),
        "onBackground/background" to (s.onBackground to s.background),
        "onSurface/surface" to (s.onSurface to s.surface),
        "onSurfaceVariant/background" to (s.onSurfaceVariant to s.background),
        "onSurfaceVariant/surfaceContainerLowest" to (s.onSurfaceVariant to s.surfaceContainerLowest),
        "primary/background (links, authors)" to (s.primary to s.background),
        "error/background" to (s.error to s.background),
        "onBar/bar" to (f.onBar to f.bar),
        "onBarMuted/bar" to (f.onBarMuted to f.bar),
        "trim/bar (selected tab)" to (f.trim to f.bar),
        "onMine/mine" to (f.onMine to f.mine),
        "onMineMuted/mine" to (f.onMineMuted to f.mine),
        "onTheirs/theirs" to (f.onTheirs to f.theirs),
        "onTheirsMuted/theirs" to (f.onTheirsMuted to f.theirs),
        "primary/theirs (author names)" to (s.primary to f.theirs),
        "onWaiting/waiting" to (f.onWaiting to f.waiting),
        "onWaitingMuted/waiting" to (f.onWaitingMuted to f.waiting),
        "error/theirs (not sent)" to (s.error to f.theirs),
    )

    private fun check(name: String, s: ColorScheme, f: FirlColors) {
        val low = pairs(s, f).mapValues { (_, p) -> contrast(p.first, p.second) }.filterValues { it < 4.5 }
        assertTrue("$name below 4.5:1: $low", low.isEmpty())
    }

    @Test
    fun lightTextIsReadable() = check("light", FirlLightScheme, LightFirlColors)

    @Test
    fun darkTextIsReadable() = check("dark", FirlDarkScheme, DarkFirlColors)
}
