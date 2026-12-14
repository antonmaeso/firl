package dev.firl.designsystem

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/** firl's palette: navy, maroon and gold on warm paper. */
object FirlPalette {
    val Navy = Color(0xFF14213D)
    val NavyDeep = Color(0xFF0A1020)
    val NavyNight = Color(0xFF0E1526)
    val Maroon = Color(0xFF7B1E2C)
    val MaroonDeep = Color(0xFF5C1520)
    val MaroonNight = Color(0xFF9E3443)
    val Gold = Color(0xFFC9A43A)
    val GoldLight = Color(0xFFE3C566)
    val GoldDeep = Color(0xFF7A5F0E)
    val Paper = Color(0xFFF5F1E6)
    val PaperLight = Color(0xFFFFFDF7)
    val PaperLine = Color(0xFFE2D8C1)
    val Ink = Color(0xFF14213D)
    val InkMuted = Color(0xFF4E5568)
    val Mist = Color(0xFFC7CCDA)
}

/**
 * The colours Material 3's scheme has no slot for: the navy bars and their
 * gold trim, and the kinds of message bubble.
 */
@Immutable
data class FirlColors(
    /** Top and bottom bars. */
    val bar: Color,
    /** Titles and icons on [bar]. */
    val onBar: Color,
    /** Second lines on [bar]. */
    val onBarMuted: Color,
    /** The thin line under a top bar, and the selected tab. */
    val trim: Color,
    /** My messages. */
    val mine: Color,
    val onMine: Color,
    /** Time and status lines in my messages. */
    val onMineMuted: Color,
    /** Other people's messages. */
    val theirs: Color,
    val onTheirs: Color,
    /** Time and status lines in their messages. */
    val onTheirsMuted: Color,
    /** The edge of their messages. */
    val theirsEdge: Color,
    /** My messages nobody's phone has yet (queued or out of reach): gold. */
    val waiting: Color,
    val onWaiting: Color,
    val onWaitingMuted: Color,
    /** The gold edge of a waiting message, and of one only some phones have. */
    val waitingEdge: Color,
)

internal val LightFirlColors = FirlColors(
    bar = FirlPalette.Navy,
    onBar = FirlPalette.Paper,
    onBarMuted = FirlPalette.Mist,
    trim = FirlPalette.Gold,
    mine = FirlPalette.Maroon,
    onMine = Color.White,
    onMineMuted = Color(0xFFEBCFD3),
    theirs = FirlPalette.PaperLight,
    onTheirs = FirlPalette.Ink,
    onTheirsMuted = FirlPalette.InkMuted,
    theirsEdge = FirlPalette.PaperLine,
    waiting = Color(0xFFF3E6B8),
    onWaiting = FirlPalette.Ink,
    onWaitingMuted = Color(0xFF5C470A),
    waitingEdge = FirlPalette.Gold,
)

internal val DarkFirlColors = FirlColors(
    bar = FirlPalette.NavyDeep,
    onBar = Color(0xFFEDE7D8),
    onBarMuted = FirlPalette.Mist,
    trim = FirlPalette.Gold,
    mine = FirlPalette.MaroonNight,
    onMine = Color.White,
    onMineMuted = Color(0xFFF2C8CF),
    theirs = Color(0xFF1D2842),
    onTheirs = Color(0xFFEDE7D8),
    onTheirsMuted = Color(0xFFB9BFCE),
    theirsEdge = Color(0xFF2C3752),
    waiting = Color(0xFF574510),
    onWaiting = Color(0xFFF3E6B8),
    onWaitingMuted = FirlPalette.GoldLight,
    waitingEdge = FirlPalette.GoldLight,
)

/** Light: maroon actions on paper, navy text. */
val FirlLightScheme: ColorScheme = lightColorScheme(
    primary = FirlPalette.Maroon,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFF2E2DF),
    onPrimaryContainer = FirlPalette.MaroonDeep,
    inversePrimary = Color(0xFFF2B8C0),
    secondary = FirlPalette.Navy,
    onSecondary = FirlPalette.Paper,
    secondaryContainer = Color(0xFFDCE1EC),
    onSecondaryContainer = FirlPalette.Navy,
    tertiary = FirlPalette.GoldDeep,
    onTertiary = Color.White,
    tertiaryContainer = Color(0xFFF3E6B8),
    onTertiaryContainer = Color(0xFF3D3006),
    background = FirlPalette.Paper,
    onBackground = FirlPalette.Ink,
    surface = FirlPalette.Paper,
    onSurface = FirlPalette.Ink,
    surfaceVariant = Color(0xFFEDE7D8),
    onSurfaceVariant = FirlPalette.InkMuted,
    surfaceTint = FirlPalette.Maroon,
    inverseSurface = FirlPalette.Navy,
    inverseOnSurface = FirlPalette.Paper,
    error = Color(0xFFBA1A1A),
    onError = Color.White,
    errorContainer = Color(0xFFFFDAD6),
    onErrorContainer = Color(0xFF410002),
    outline = Color(0xFF7D7A6E),
    outlineVariant = FirlPalette.PaperLine,
    scrim = Color.Black,
    surfaceBright = FirlPalette.PaperLight,
    surfaceDim = Color(0xFFE4DDCB),
    surfaceContainerLowest = FirlPalette.PaperLight,
    surfaceContainerLow = Color(0xFFFAF6EC),
    surfaceContainer = Color(0xFFF2EDE0),
    surfaceContainerHigh = Color(0xFFEDE7D8),
    surfaceContainerHighest = Color(0xFFE7E0CF),
)

/**
 * Dark: deep navy ground, gold kept. Actions turn rose with maroon text, so
 * text buttons and links stay readable on navy; my bubbles stay maroon.
 */
val FirlDarkScheme: ColorScheme = darkColorScheme(
    primary = Color(0xFFE8A3AE),
    onPrimary = Color(0xFF4A0F18),
    primaryContainer = FirlPalette.MaroonDeep,
    onPrimaryContainer = Color(0xFFF7D9DD),
    inversePrimary = FirlPalette.Maroon,
    secondary = Color(0xFFB9C3DC),
    onSecondary = FirlPalette.Navy,
    secondaryContainer = Color(0xFF2C3752),
    onSecondaryContainer = Color(0xFFDCE1EC),
    tertiary = FirlPalette.GoldLight,
    onTertiary = Color(0xFF2E2405),
    tertiaryContainer = Color(0xFF574510),
    onTertiaryContainer = Color(0xFFF3E6B8),
    background = FirlPalette.NavyNight,
    onBackground = Color(0xFFEDE7D8),
    surface = FirlPalette.NavyNight,
    onSurface = Color(0xFFEDE7D8),
    surfaceVariant = Color(0xFF232F4B),
    onSurfaceVariant = Color(0xFFB9BFCE),
    surfaceTint = Color(0xFFE8A3AE),
    inverseSurface = Color(0xFFEDE7D8),
    inverseOnSurface = FirlPalette.Navy,
    error = Color(0xFFFFB4AB),
    onError = Color(0xFF690005),
    errorContainer = Color(0xFF93000A),
    onErrorContainer = Color(0xFFFFDAD6),
    outline = Color(0xFF8E95A8),
    outlineVariant = Color(0xFF2C3752),
    scrim = Color.Black,
    surfaceBright = Color(0xFF2A3550),
    surfaceDim = FirlPalette.NavyNight,
    surfaceContainerLowest = FirlPalette.NavyDeep,
    surfaceContainerLow = Color(0xFF141D33),
    surfaceContainer = Color(0xFF18223A),
    surfaceContainerHigh = Color(0xFF1D2842),
    surfaceContainerHighest = Color(0xFF232F4B),
)
