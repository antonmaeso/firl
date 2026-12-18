package dev.firl.platform.android

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import dev.firl.platform.PhotoPicker
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Picks the owner's photo with Android's photo picker (no permission needed:
 * the app only sees the one photo chosen) and makes it small (ADR 0065).
 */
class AndroidPhotoPicker : PhotoPicker {
    @Composable
    override fun rememberPick(onPhoto: (ByteArray) -> Unit, onProblem: () -> Unit): () -> Unit {
        val context = LocalActivity.current?.applicationContext
        val scope = rememberCoroutineScope()
        val photo by rememberUpdatedState(onPhoto)
        val problem by rememberUpdatedState(onProblem)
        val launcher = rememberLauncherForActivityResult(PickVisualMedia()) { uri ->
            if (uri == null || context == null) return@rememberLauncherForActivityResult
            scope.launch {
                val made = withContext(Dispatchers.IO) { runCatching { read(context, uri)?.let(Photos::square) }.getOrNull() }
                if (made != null) photo(made) else problem()
            }
        }
        return { launcher.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly)) }
    }

    // At most MAX_PICKED bytes: a larger file is refused, not read whole.
    private fun read(context: Context, uri: Uri): ByteArray? =
        context.contentResolver.openInputStream(uri)?.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                out.write(buffer, 0, n)
                if (out.size() > Photos.MAX_PICKED) return null
            }
            out.toByteArray()
        }
}

/** Making photos small, and reading them back for the screen (ADR 0065). */
object Photos {
    /** The side of the photos made, in pixels (`Photo.SIDE`). */
    const val SIDE = 256

    /** The largest photo made, in bytes (the core's `MAX_PHOTO`). */
    const val MAX_BYTES = 32 * 1024

    /** The largest picked file read, in bytes. */
    const val MAX_PICKED = 40 * 1024 * 1024

    /** The largest side decoded for the screen: anything larger is read scaled down. */
    private const val MAX_SHOWN = 512

    /**
     * [picked] (any image Android reads) as a [SIDE] × [SIDE] JPEG cut from
     * its middle, of at most [MAX_BYTES]: a new image, so the original's
     * metadata (place, time, camera) is left behind. Null if it isn't an image.
     */
    fun square(picked: ByteArray): ByteArray? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(picked, 0, picked.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val options = BitmapFactory.Options().apply {
            inSampleSize = sampleSize(minOf(bounds.outWidth, bounds.outHeight), SIDE)
        }
        val full = BitmapFactory.decodeByteArray(picked, 0, picked.size, options) ?: return null
        val side = minOf(full.width, full.height)
        val cut = Bitmap.createBitmap(full, (full.width - side) / 2, (full.height - side) / 2, side, side)
        val small = Bitmap.createScaledBitmap(cut, SIDE, SIDE, true)
        for (quality in listOf(85, 75, 65, 55, 45, 35)) {
            val out = ByteArrayOutputStream()
            small.compress(Bitmap.CompressFormat.JPEG, quality, out)
            if (out.size() <= MAX_BYTES) return out.toByteArray()
        }
        return null
    }

    /**
     * A photo someone sent, for the screen; null if it isn't one. Only
     * JPEGs of at most [MAX_BYTES] reach here (the core checks), and large
     * ones are read scaled down, so a strange one can't take much memory.
     */
    fun decode(jpeg: ByteArray): Bitmap? {
        if (jpeg.size > MAX_BYTES) return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0 || bounds.outMimeType != "image/jpeg") return null
        val options = BitmapFactory.Options().apply {
            inSampleSize = sampleSize(maxOf(bounds.outWidth, bounds.outHeight), MAX_SHOWN)
        }
        return BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, options)
    }

    /** The power of two to divide [side] by so it stays at least [wanted] (and at most twice it). */
    fun sampleSize(side: Int, wanted: Int): Int {
        var n = 1
        while (side / (n * 2) >= wanted) n *= 2
        return n
    }
}
