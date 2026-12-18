package dev.firl.platform.android

import android.content.Context
import android.content.pm.PackageManager
import androidx.compose.runtime.Composable
import dev.firl.platform.PhoneTouch
import dev.firl.platform.TouchProblem
import dev.firl.platform.TouchState

/**
 * The touch this phone uses: NFC when the phone has it (ADR 0037), else
 * Bluetooth held close (ADR 0068). Chosen by the hardware, not by a setting:
 * a phone is never listening on both at once.
 */
class CarrierTouch(context: Context, private val nfc: NfcTouch = NfcTouch(), private val bluetooth: BleTouch = BleTouch()) :
    PhoneTouch {
    private val usesNfc = context.packageManager.hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION)

    override val byBluetooth: Boolean get() = !usesNfc

    @Composable
    override fun rememberTouch(
        attempt: Int,
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState =
        if (usesNfc) {
            nfc.rememberTouch(attempt, mine, onTheirs, onProblem)
        } else {
            bluetooth.rememberTouch(attempt, mine, onTheirs, onProblem)
        }
}
