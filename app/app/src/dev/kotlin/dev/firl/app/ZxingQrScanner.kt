package dev.firl.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.runtime.Composable
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import dev.firl.platform.QrScanner

/**
 * Scans with the ZXing camera screen (it asks for the camera itself). Dev
 * only (the user's choice, 2026-12-18; ADR 0068 point 12): release builds
 * meet over NFC or Bluetooth, and hold neither this nor the camera library
 * (`scripts/check-release-apk.sh`).
 */
class ZxingQrScanner : QrScanner {
    @Composable
    override fun rememberScan(onCode: (String?) -> Unit): () -> Unit {
        val launcher = rememberLauncherForActivityResult(ScanContract()) { result -> onCode(result.contents) }
        return {
            launcher.launch(
                ScanOptions()
                    .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                    .setPrompt("Scan the other phone's code")
                    .setBeepEnabled(false)
            )
        }
    }
}
