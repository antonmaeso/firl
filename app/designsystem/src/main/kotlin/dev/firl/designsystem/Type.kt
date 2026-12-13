package dev.firl.designsystem

import androidx.compose.material3.Typography
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

// Both fonts are variable and bundled in res/font, under the SIL Open Font
// License 1.1 (texts in src/main/assets/licenses): no download at run time.

@OptIn(ExperimentalTextApi::class)
private fun fraunces(weight: Int) = Font(
    R.font.fraunces,
    weight = FontWeight(weight),
    // Optical size for headings; "soft" and "wonky" left at their defaults.
    variationSettings = FontVariation.Settings(FontVariation.weight(weight), FontVariation.Setting("opsz", 48f)),
)

@OptIn(ExperimentalTextApi::class)
private fun inter(weight: Int) = Font(
    R.font.inter,
    weight = FontWeight(weight),
    variationSettings = FontVariation.Settings(FontVariation.weight(weight), FontVariation.Setting("opsz", 14f)),
)

/** Serif for headings. */
val Fraunces = FontFamily(fraunces(500), fraunces(600), fraunces(700))

/** Sans for everything else. */
val Inter = FontFamily(inter(400), inter(500), inter(600))

private fun heading(size: Int, line: Int, weight: FontWeight) = TextStyle(
    fontFamily = Fraunces,
    fontWeight = weight,
    fontSize = size.sp,
    lineHeight = line.sp,
    letterSpacing = (-0.01).em,
)

private fun body(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) = TextStyle(
    fontFamily = Inter,
    fontWeight = weight,
    fontSize = size.sp,
    lineHeight = line.sp,
)

/** Fraunces headings over Inter text, as in the mockups. */
val FirlTypography = Typography(
    displayLarge = heading(57, 64, FontWeight.Bold),
    displayMedium = heading(45, 52, FontWeight.Bold),
    displaySmall = heading(36, 44, FontWeight.Bold),
    headlineLarge = heading(32, 40, FontWeight.Bold),
    headlineMedium = heading(28, 36, FontWeight.Bold),
    headlineSmall = heading(24, 32, FontWeight.SemiBold),
    titleLarge = heading(20, 28, FontWeight.SemiBold),
    titleMedium = body(16, 24, FontWeight.SemiBold),
    titleSmall = body(14, 20, FontWeight.SemiBold),
    bodyLarge = body(16, 24),
    bodyMedium = body(15, 22),
    bodySmall = body(13, 18),
    labelLarge = body(15, 20, FontWeight.SemiBold),
    labelMedium = body(12, 16, FontWeight.Medium),
    labelSmall = body(11, 16, FontWeight.Medium),
)
