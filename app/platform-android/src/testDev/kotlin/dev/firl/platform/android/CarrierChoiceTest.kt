package dev.firl.platform.android

import kotlin.test.assertEquals
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

/** Which carrier a phone meets over (ADR 0068 point 2). */
class CarrierChoiceTest {
    @Test
    fun withoutNfcAlwaysBluetooth() {
        for (chosen in listOf(true, false)) {
            assertEquals(true, usesBluetooth(hasNfc = false, hasBluetooth = true, chosen = chosen))
            // No Bluetooth either: BleTouch says so (MISSING).
            assertEquals(true, usesBluetooth(hasNfc = false, hasBluetooth = false, chosen = chosen))
        }
    }

    @Test
    fun withNfcBluetoothOnlyWhenChosen() {
        assertEquals(false, usesBluetooth(hasNfc = true, hasBluetooth = true, chosen = false))
        assertEquals(true, usesBluetooth(hasNfc = true, hasBluetooth = true, chosen = true))
    }

    @Test
    fun aChoiceNeedsBluetooth() {
        assertEquals(false, usesBluetooth(hasNfc = true, hasBluetooth = false, chosen = true))
    }

    @Test
    fun aPhoneWithNfcStartsOnBluetooth() {
        assertTrue(usesBluetooth(hasNfc = true, hasBluetooth = true, chosen = MEET_BY_BLUETOOTH_FIRST))
    }
}
