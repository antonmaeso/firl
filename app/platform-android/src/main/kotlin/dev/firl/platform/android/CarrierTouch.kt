package dev.firl.platform.android

import android.content.Context
import android.content.pm.PackageManager
import androidx.compose.runtime.Composable
import dev.firl.platform.PhoneTouch
import dev.firl.platform.Settings
import dev.firl.platform.TouchLog
import dev.firl.platform.TouchProblem
import dev.firl.platform.TouchState

/**
 * The touch this phone uses: NFC when the phone has it (ADR 0037), else
 * Bluetooth held close (ADR 0068). On a phone with both the person may
 * choose Bluetooth ([Settings.meetByBluetooth]). A phone is never listening
 * on both at once.
 */
class CarrierTouch(
    context: Context,
    private val settings: Settings,
    log: TouchLog = TouchLog.NONE,
    private val nfc: NfcTouch = NfcTouch(),
    private val bluetooth: BleTouch = BleTouch(log),
) : PhoneTouch {
    private val hasNfc = context.packageManager.hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION)
    private val hasBluetooth = context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)

    // Read in composition: a choice redraws the Meet screen on the other carrier.
    override val byBluetooth: Boolean get() = usesBluetooth(hasNfc, hasBluetooth, settings.meetByBluetooth)

    override val canChoose: Boolean get() = hasNfc && hasBluetooth

    override fun choose(bluetooth: Boolean) {
        if (canChoose) settings.meetByBluetooth = bluetooth
    }

    @Composable
    override fun rememberTouch(
        attempt: Int,
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState =
        if (byBluetooth) {
            bluetooth.rememberTouch(attempt, mine, onTheirs, onProblem)
        } else {
            nfc.rememberTouch(attempt, mine, onTheirs, onProblem)
        }
}

/** A phone with NFC too meets over Bluetooth until the person switches to NFC (the user's choice, 2026-12-18, ADR 0068 point 12). */
internal const val MEET_BY_BLUETOOTH_FIRST = true

/**
 * Whether a phone meets over Bluetooth: always without NFC (BleTouch then
 * says if Bluetooth is missing too), and with NFC only if the person chose
 * it and there is Bluetooth LE.
 */
internal fun usesBluetooth(hasNfc: Boolean, hasBluetooth: Boolean, chosen: Boolean): Boolean =
    !hasNfc || (hasBluetooth && chosen)
