package dev.firl.designsystem

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// Pairs of (background, initial) per name, light then dark; all pass 4.5:1.
private val LightTints = listOf(
    Color(0xFFDCEAF7) to Color(0xFF1E4A73),
    Color(0xFFDDF0E1) to Color(0xFF1F5A2C),
    Color(0xFFE6E0F5) to Color(0xFF46307A),
    Color(0xFFF6E1D3) to Color(0xFF7A3514),
    Color(0xFFF4E3EA) to Color(0xFF7A2347),
    Color(0xFFEFE9D8) to Color(0xFF5A4712),
)
private val DarkTints = LightTints.map { (bg, fg) -> fg to bg }

/** Which tint a name gets: the same name, the same colour, every time. */
fun avatarTint(name: String): Int = name.hashCode().mod(LightTints.size)

/**
 * Turns photo bytes (a JPEG) into a picture for the screen; null if they
 * aren't one. The app provides it (decoding needs Android); without it,
 * avatars show the first letter.
 */
val LocalPhotoDecoder = staticCompositionLocalOf<(ByteArray) -> ImageBitmap?> { { null } }

/**
 * The photo a person sent when met (ADR 0065), by their id; null if none.
 * The app provides it, and provides a new one when photos change.
 */
val LocalPersonPhoto = compositionLocalOf<(String) -> ByteArray?> { { null } }

/**
 * A person's or chat's photo, or their first letter in a coloured circle.
 * [photo] is shown if given; else the photo of [personId] ([LocalPersonPhoto]).
 * Decorative: screen readers skip it.
 */
@Composable
fun Avatar(name: String, modifier: Modifier = Modifier, size: Dp = 48.dp, personId: String? = null, photo: ByteArray? = null) {
    val bytes = photo ?: personId?.let(LocalPersonPhoto.current)
    val decode = LocalPhotoDecoder.current
    val picture = remember(bytes) { bytes?.let { runCatching { decode(it) }.getOrNull() } }
    if (picture != null) {
        Image(
            picture,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = modifier.size(size).clip(CircleShape).clearAndSetSemantics { },
        )
        return
    }
    val dark = FirlTheme.colors == DarkFirlColors
    val (bg, fg) = (if (dark) DarkTints else LightTints)[avatarTint(name)]
    Box(
        modifier.size(size).background(bg, CircleShape).clearAndSetSemantics { },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            name.trim().firstOrNull()?.uppercase() ?: "?",
            color = fg,
            fontFamily = Fraunces,
            fontSize = (size.value * 0.4f).sp,
            style = MaterialTheme.typography.titleLarge,
        )
    }
}
