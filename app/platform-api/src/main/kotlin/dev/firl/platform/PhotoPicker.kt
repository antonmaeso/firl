package dev.firl.platform

import androidx.compose.runtime.Composable

/** Lets the owner choose their own photo from the phone's photos (ADR 0065). */
interface PhotoPicker {
    /**
     * Returns a function that opens the phone's photo picker. [onPhoto] gets
     * the chosen photo made small: a square JPEG of at most 32 KiB, without
     * the original's metadata (place, time, camera). [onProblem] is called
     * if it couldn't be read; nothing is called if the person went back.
     */
    @Composable
    fun rememberPick(onPhoto: (ByteArray) -> Unit, onProblem: () -> Unit): () -> Unit
}
