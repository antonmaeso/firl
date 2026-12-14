package dev.firl.designsystem

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.unit.dp

private val LocalFirlColors = staticCompositionLocalOf { LightFirlColors }

/** Rounder than Material's defaults: pill buttons, soft cards. */
val FirlShapes = Shapes(
    extraSmall = RoundedCornerShape(6.dp),
    small = RoundedCornerShape(12.dp),
    medium = RoundedCornerShape(18.dp),
    large = RoundedCornerShape(24.dp),
    extraLarge = RoundedCornerShape(28.dp),
)

/**
 * firl's look: navy bars with a gold line, maroon actions, warm paper, Fraunces
 * headings over Inter. Dark when [dark]: the system's choice unless the
 * caller passes the person's own.
 */
@Composable
fun FirlTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalFirlColors provides if (dark) DarkFirlColors else LightFirlColors) {
        MaterialTheme(
            colorScheme = if (dark) FirlDarkScheme else FirlLightScheme,
            typography = FirlTypography,
            shapes = FirlShapes,
            content = content,
        )
    }
}

/** Shortcuts to firl's own colours, beside `MaterialTheme`. */
object FirlTheme {
    /** Bars, trim and bubbles of the current scheme. */
    val colors: FirlColors
        @Composable @ReadOnlyComposable
        get() = LocalFirlColors.current
}
