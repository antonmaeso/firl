package dev.firl.app

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import dev.firl.platform.PhoneTouch
import dev.firl.platform.TouchProblem
import dev.firl.platform.TouchState
import java.io.File
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/** The folder `scripts/maestro-tests.sh` makes in the phone's folder for flows that meet by touch. */
internal const val TOUCH_BY_FILES_FOR_TESTS = "e2e-touch"

/**
 * **Dev builds only:** stands in for the radio on an emulator, which nothing can touch. The other
 * phone's bytes come in the file `in` and this phone's go out in `out` (hex), which only `adb` on a
 * debuggable app can reach. Everything after the swap is the real meeting: the handshake, the emoji
 * and both Confirms (ADR 0045).
 */
internal class FileTouch(private val folder: File) : PhoneTouch {
    @Composable
    override fun rememberTouch(
        attempt: Int,
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState {
        val offer by rememberUpdatedState(mine)
        val give by rememberUpdatedState(onTheirs)
        LaunchedEffect(attempt) {
            while (true) {
                withContext(Dispatchers.IO) { swap { offer() } }?.let { give(it) }
                delay(300.milliseconds)
            }
        }
        return TouchState.READY
    }

    /** One swap, if the other phone's bytes are there and this phone takes a touch now. */
    fun swap(mine: () -> ByteArray?): ByteArray? {
        val theirs = File(folder, "in")
        if (!theirs.exists()) return null
        val ours = mine() ?: return null
        val bytes = theirs.readText().trim().hexToByteArray()
        theirs.delete()
        // Renamed, so that nobody reads half of it.
        val half = File(folder, "out.half")
        half.writeText(ours.toHexString())
        half.renameTo(File(folder, "out"))
        return bytes
    }
}
