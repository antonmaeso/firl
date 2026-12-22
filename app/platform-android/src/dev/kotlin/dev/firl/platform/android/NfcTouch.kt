package dev.firl.platform.android

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.nfc.NfcAdapter
import android.nfc.Tag
import android.nfc.cardemulation.CardEmulation
import android.nfc.cardemulation.HostApduService
import android.nfc.tech.IsoDep
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.core.util.Consumer
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import dev.firl.platform.PhoneTouch
import dev.firl.platform.TouchProblem
import dev.firl.platform.TouchState
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean

/**
 * [PhoneTouch] over NFC. Android by itself looks for cards and answers as
 * one, by turns: whichever phone sees the other first is the reader.
 *
 * Never switch reader mode on and off to help that along: it hung the NFC
 * service of a BV9800 Pro (spike S6, ADR 0037).
 */
class NfcTouch : PhoneTouch {
    @Composable
    override fun rememberTouch(
        attempt: Int,
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState {
        val activity = LocalActivity.current as? ComponentActivity
        val nfc = remember(activity) {
            activity?.takeIf { it.packageManager.hasSystemFeature(PackageManager.FEATURE_NFC_HOST_CARD_EMULATION) }
                ?.let { NfcAdapter.getDefaultAdapter(it) }
        }
        if (activity == null || nfc == null) return TouchState.MISSING

        var on by remember { mutableStateOf(nfc.isEnabled) }
        val give by rememberUpdatedState(mine)
        val take by rememberUpdatedState(onTheirs)
        val fail by rememberUpdatedState(onProblem)
        // A new attempt closes this screen's listening and opens it again, like
        // leaving the app and coming back: foreground dispatch and the
        // preferred card service, not reader mode (see above).
        DisposableEffect(activity, nfc, attempt) {
            val screen = TouchScreen(activity, nfc, { give() }, { take(it) }, { fail(it) }) { on = it }
            screen.open()
            onDispose { screen.close() }
        }
        return if (on) TouchState.READY else TouchState.SWITCHED_OFF
    }
}

/** One shown screen that can be touched. */
internal class TouchScreen(
    private val activity: ComponentActivity,
    private val nfc: NfcAdapter,
    private val mine: () -> ByteArray?,
    private val onTheirs: (ByteArray) -> Unit,
    private val onProblem: (TouchProblem) -> Unit,
    private val onSwitched: (Boolean) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val card = CardSwap(mine) { theirs -> tell { onTheirs(theirs) } }
    private val cards = CardEmulation.getInstance(nfc)
    private val reading = AtomicBoolean()

    @Volatile private var closed = false

    private val lifecycle = LifecycleEventObserver { _, event ->
        when (event) {
            Lifecycle.Event.ON_RESUME -> listen()
            Lifecycle.Event.ON_PAUSE -> rest()
            else -> {}
        }
    }

    // A card found while this screen is in front comes here, not to other apps.
    private val found = Consumer<Intent> { intent ->
        @Suppress("DEPRECATION")
        val tag = intent.getParcelableExtra<Tag>(NfcAdapter.EXTRA_TAG)
        if (tag != null && reading.compareAndSet(false, true)) Thread { read(tag) }.start()
    }

    // NFC was switched on or off, or its service restarted after a crash and
    // has forgotten this screen.
    private val switched = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (activity.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) listen()
        }
    }

    fun open() {
        activity.addOnNewIntentListener(found)
        activity.registerReceiver(switched, IntentFilter(NfcAdapter.ACTION_ADAPTER_STATE_CHANGED))
        activity.lifecycle.addObserver(lifecycle) // also tells it about a resume that already happened
    }

    fun close() {
        closed = true
        activity.lifecycle.removeObserver(lifecycle)
        activity.unregisterReceiver(switched)
        activity.removeOnNewIntentListener(found)
        if (activity.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) rest()
        if (TouchCardService.screen === this) TouchCardService.screen = null
    }

    private fun listen() {
        TouchCardService.screen = this
        onSwitched(nfc.isEnabled)
        if (!nfc.isEnabled) return
        cards.setPreferredService(activity, ComponentName(activity, TouchCardService::class.java))
        val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0 // Android adds the card to it
        val here = Intent(activity, activity.javaClass).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
        nfc.enableForegroundDispatch(
            activity,
            PendingIntent.getActivity(activity, 0, here, mutable),
            null,
            arrayOf(arrayOf(IsoDep::class.java.name)),
        )
    }

    private fun rest() {
        if (TouchCardService.screen === this) TouchCardService.screen = null
        card.left()
        if (!nfc.isEnabled) return
        nfc.disableForegroundDispatch(activity)
        cards.unsetPreferredService(activity)
    }

    private fun tell(what: () -> Unit) {
        main.post { if (!closed) what() }
    }

    /** This phone saw the other first. */
    private fun read(tag: Tag) {
        try {
            val link = IsoDep.get(tag) ?: return
            link.connect()
            link.timeout = 1000
            val give = mine() ?: return
            val theirs = readerSwap(give, link::transceive)
            tell { onTheirs(theirs) }
        } catch (e: NotReady) {
            tell { onProblem(TouchProblem.NOT_READY) }
        } catch (e: IOException) {
            tell { onProblem(TouchProblem.BROKEN) }
        } catch (e: SecurityException) { // Android: the card left before we began
            tell { onProblem(TouchProblem.BROKEN) }
        } finally {
            reading.set(false)
        }
    }

    /** The other phone saw this one first: its next command. */
    fun asCard(command: ByteArray): ByteArray = card.answer(command)

    fun cardLeft() {
        if (card.underWay) tell { onProblem(TouchProblem.BROKEN) }
        card.left()
    }
}

/** Answers a phone that touches this one, but only while a [TouchScreen] is shown. */
class TouchCardService : HostApduService() {
    override fun processCommandApdu(command: ByteArray, extras: Bundle?): ByteArray = screen?.asCard(command) ?: REFUSED

    override fun onDeactivated(reason: Int) {
        screen?.cardLeft()
    }

    internal companion object {
        @Volatile var screen: TouchScreen? = null
    }
}
