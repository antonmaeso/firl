package dev.firl.spike.nfc

import android.nfc.cardemulation.HostApduService
import android.os.Bundle

/** Answers the other phone while this one is the card. */
class CardService : HostApduService() {
    override fun processCommandApdu(command: ByteArray, extras: Bundle?): ByteArray = screen?.asCard(command) ?: NO
    override fun onDeactivated(reason: Int) { screen?.cardLeft() }

    companion object {
        /** The open screen; without it, this phone answers nobody. */
        @Volatile var screen: MainActivity? = null
    }
}
