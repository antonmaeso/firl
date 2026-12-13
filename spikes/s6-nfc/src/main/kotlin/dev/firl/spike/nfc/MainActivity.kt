package dev.firl.spike.nfc

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Color
import android.nfc.NfcAdapter
import android.nfc.Tag
import android.nfc.cardemulation.CardEmulation
import android.nfc.tech.IsoDep
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.os.VibrationEffect
import android.os.Vibrator
import android.view.Gravity
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import java.io.File
import java.io.IOException
import org.json.JSONArray
import org.json.JSONObject

/**
 * Touch two phones together; they find out who reads and who answers.
 *
 * Android by itself looks for cards and answers as one, by turns; whoever
 * sees the other first reads. Never switch reader mode on and off to help:
 * on a BV9800 Pro (Android 9) that hung the NFC chip, and Android's watchdog
 * restarted its whole NFC service (README, Findings).
 */
class MainActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    private val nfc by lazy { NfcAdapter.getDefaultAdapter(this) }
    private val log by lazy { File(filesDir, "touches.jsonl") }
    private lateinit var title: TextView
    private lateinit var detail: TextView
    private lateinit var back: LinearLayout

    private val lock = Any()
    private var shown = false
    private var busy = false // a swap is under way
    private var resting = false
    private var good = 0
    private var lost = 0
    private val card = Card(SystemClock::elapsedRealtime)
    private var cardSince = 0L

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        title = TextView(this).apply { textSize = 34f; gravity = Gravity.CENTER; setTextColor(Color.BLACK) }
        detail = TextView(this).apply { textSize = 18f; gravity = Gravity.CENTER; setTextColor(Color.DKGRAY); setPadding(0, 40, 0, 80) }
        back = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(60, 60, 60, 60)
            addView(title)
            addView(detail)
            addView(Button(this@MainActivity).apply {
                text = "Start counting again"
                setOnClickListener { log.renameTo(File(filesDir, "touches-${System.currentTimeMillis()}.jsonl")); good = 0; lost = 0; ready() }
            })
        }
        setContentView(back)
        registerReceiver(nfcBack, IntentFilter(NfcAdapter.ACTION_ADAPTER_STATE_CHANGED))
        if (log.exists()) log.readLines().map { JSONObject(it).getString("result") }.let { r ->
            good = r.count { it == "ok" }
            lost = r.count { it == "lost" }
        }
    }

    /** NFC was switched on, or its service came back after a crash: it has forgotten this screen. */
    private val nfcBack = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (!shown) return
            val state = intent.getIntExtra(NfcAdapter.EXTRA_ADAPTER_STATE, 0)
            if (state == NfcAdapter.STATE_ON || state == NfcAdapter.STATE_OFF) {
                synchronized(lock) { busy = false; cardSince = 0 }
                listen()
            }
        }
    }

    override fun onResume() {
        super.onResume()
        CardService.screen = this
        shown = true
        listen()
    }

    private fun listen() {
        if (nfc?.isEnabled != true) return show("Switch NFC on", "in the phone's settings, then come back", Color.YELLOW)
        CardEmulation.getInstance(nfc).setPreferredService(this, ComponentName(this, CardService::class.java))
        // Cards found outside reader mode come here, not to other apps.
        val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        val here = PendingIntent.getActivity(this, 0, Intent(this, javaClass).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), mutable)
        nfc.enableForegroundDispatch(this, here, null, arrayOf(arrayOf(IsoDep::class.java.name)))
        if (synchronized(lock) { !busy && !resting }) ready()
    }

    override fun onPause() {
        super.onPause()
        shown = false
        if (nfc?.isEnabled != true) return
        nfc.disableForegroundDispatch(this)
        CardEmulation.getInstance(nfc).unsetPreferredService(this)
    }

    override fun onDestroy() {
        unregisterReceiver(nfcBack)
        if (CardService.screen === this) CardService.screen = null
        super.onDestroy()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        @Suppress("DEPRECATION")
        val tag = intent.getParcelableExtra<Tag>(NfcAdapter.EXTRA_TAG) ?: return
        Thread { asReader(tag) }.start()
    }

    private fun ready() {
        synchronized(lock) { busy = false; resting = false }
        show("Touch the phones", "back to back, and hold them still", Color.WHITE)
    }

    // This phone saw the other first.
    private fun asReader(tag: Tag) {
        synchronized(lock) { if (busy || resting) return; busy = true }
        val began = SystemClock.elapsedRealtime()
        val sid = random(8)
        val steps = mutableListOf<Long>()
        val link = IsoDep.get(tag)
        val problem = try {
            link ?: throw Refused("not a card")
            link.connect()
            link.timeout = 1000
            read(link::transceive, sid, SystemClock::elapsedRealtime) { steps += it }
            null
        } catch (e: IOException) {
            e
        } catch (e: SecurityException) { // the card left before we began
            e
        }
        val took = SystemClock.elapsedRealtime() - began
        ended("reader", hex(sid), steps, took, problem?.let { it.message ?: it.javaClass.simpleName })
    }

    /** The other phone saw this one first: its next command. */
    fun asCard(command: ByteArray): ByteArray {
        val answer = synchronized(lock) {
            if (!shown || resting) return NO
            if (command.contentEquals(select())) { busy = true; cardSince = SystemClock.elapsedRealtime() }
            card.answer(command)
        }
        if (card.done) ended("card", card.sid, card.took.toList(), SystemClock.elapsedRealtime() - cardSince, null)
        return answer
    }

    fun cardLeft() {
        val halfWay = synchronized(lock) { busy && !resting && cardSince > 0 }
        if (halfWay) ended("card", card.sid, card.took.toList(), SystemClock.elapsedRealtime() - cardSince, "the other phone left")
    }

    private fun ended(role: String, sid: String, steps: List<Long>, took: Long, problem: String?) {
        synchronized(lock) {
            cardSince = 0
            if (problem == null) resting = true else busy = false
        }
        val line = JSONObject().put("at", System.currentTimeMillis()).put("phone", Build.MODEL).put("role", role)
            .put("sid", sid).put("steps", JSONArray(steps)).put("ms", took)
            .put("result", if (problem == null) "ok" else "lost").put("why", problem ?: "")
        main.post {
            log.appendText("$line\n")
            if (problem == null) good++ else lost++
            if (problem != null) return@post show("Keep holding", "the link broke, trying again", Color.rgb(255, 224, 178))
            @Suppress("DEPRECATION")
            getSystemService(Vibrator::class.java).vibrate(VibrationEffect.createOneShot(150, VibrationEffect.DEFAULT_AMPLITUDE))
            show("Done! Take them apart", "${steps.joinToString(" + ")} ms · this phone was the $role", Color.rgb(200, 230, 201))
            main.postDelayed({ if (shown) ready() else synchronized(lock) { busy = false; resting = false } }, 4000)
        }
    }

    private fun show(big: String, small: String, colour: Int) {
        title.text = big
        detail.text = "$small\n\n$good touches worked · $lost broken links"
        back.setBackgroundColor(colour)
    }
}
