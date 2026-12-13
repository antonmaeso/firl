package dev.firl.platform

import androidx.compose.runtime.Composable

/** Reads a QR code with the camera. */
interface QrScanner {
    /**
     * Returns a function that opens the camera; [onCode] gets the text read,
     * or null if the person went back without scanning.
     */
    @Composable
    fun rememberScan(onCode: (String?) -> Unit): () -> Unit
}
