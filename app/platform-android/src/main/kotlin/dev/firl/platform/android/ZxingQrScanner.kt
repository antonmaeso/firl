package dev.firl.platform.android

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.runtime.Composable
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import dev.firl.platform.QrScanner

/** Scans with the ZXing camera screen (it asks for the camera itself). */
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
