package dev.firl.feature.meet

import dev.firl.platform.TouchState
import kotlin.test.assertEquals
import kotlin.test.assertNull
import org.junit.jupiter.api.Test

class TouchWordsTest {
    @Test
    fun bluetoothSaysBluetoothNotNfc() {
        // Was "NFC is off" on a phone without NFC (manual case T24).
        assertEquals("Bluetooth is off", touchWords(TouchState.SWITCHED_OFF, byBluetooth = true).title)
        assertEquals("Hold the phones together", touchWords(TouchState.READY, byBluetooth = true).title)
        assertEquals("Bluetooth is on", touchWords(TouchState.READY, byBluetooth = true).chip)
        assertEquals("Allow Bluetooth", touchWords(TouchState.NEEDS_PERMISSION, byBluetooth = true).title)
        assertEquals("This phone has no Bluetooth", touchWords(TouchState.MISSING, byBluetooth = true).title)
        for (state in TouchState.entries) {
            assertEquals(false, "NFC" in touchWords(state, byBluetooth = true).run { title + explain }, "$state over Bluetooth")
        }
    }

    @Test
    fun nfcSaysNfc() {
        assertEquals("NFC is off", touchWords(TouchState.SWITCHED_OFF, byBluetooth = false).title)
        assertEquals("Touch phones to meet", touchWords(TouchState.READY, byBluetooth = false).title)
        assertEquals("NFC is on", touchWords(TouchState.READY, byBluetooth = false).chip)
        assertEquals("This phone has no NFC", touchWords(TouchState.MISSING, byBluetooth = false).title)
    }

    @Test
    fun onlyAListeningTouchHasAChip() {
        for (bluetooth in listOf(true, false)) {
            for (state in TouchState.entries - TouchState.READY) assertNull(touchWords(state, bluetooth).chip, "$state")
        }
    }

    @Test
    fun theToggleChipShowsInEveryState() {
        assertEquals("NFC is on", carrierChip(TouchState.READY, byBluetooth = false))
        assertEquals("Bluetooth is on", carrierChip(TouchState.READY, byBluetooth = true))
        // Not listening: only the switch (the title says why), to switch back.
        assertNull(carrierChip(TouchState.SWITCHED_OFF, byBluetooth = true))
        assertNull(carrierChip(TouchState.NEEDS_PERMISSION, byBluetooth = true))
    }

    @Test
    fun theBluetoothWordsSayToCompareTheEmoji() {
        // ADR 0068 point 4: over Bluetooth the emoji are the check.
        assert("compare all four emoji" in touchWords(TouchState.READY, byBluetooth = true).explain)
    }
}
