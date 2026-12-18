package dev.firl.app

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.LocalPersonPhoto
import dev.firl.designsystem.LocalPhotoDecoder
import dev.firl.domain.Change
import dev.firl.domain.PhoneSession
import dev.firl.platform.android.Photos

/**
 * Gives every avatar people's photos (ADR 0065): the ones contacts sent when
 * met, read again when someone is met (again) or removed.
 */
@Composable
internal fun ProvidePhotos(session: PhoneSession, content: @Composable () -> Unit) {
    val phone by session.messenger.collectAsStateWithLifecycle()
    var version by remember { mutableIntStateOf(0) }
    LaunchedEffect(phone) {
        phone?.changes?.collect {
            if (it is Change.ContactAdded || it is Change.MetAgain || it is Change.ContactRemoved) version++
        }
    }
    val photos: (String) -> ByteArray? = remember(phone, version) {
        val open = phone
        val read: (String) -> ByteArray? = { id -> open?.let { runCatching { it.photo(id)?.jpeg }.getOrNull() } }
        read
    }
    CompositionLocalProvider(
        LocalPhotoDecoder provides ::decodePhoto,
        LocalPersonPhoto provides photos,
        content = content,
    )
}

private fun decodePhoto(jpeg: ByteArray): ImageBitmap? = Photos.decode(jpeg)?.asImageBitmap()
