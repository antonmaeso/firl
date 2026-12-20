package dev.firl.platform.android

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.BluetoothLeAdvertiser
import android.bluetooth.le.BluetoothLeScanner
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import dev.firl.platform.NearbyTouch
import dev.firl.platform.TouchProblem
import dev.firl.platform.TouchLog
import dev.firl.platform.TouchState
import dev.firl.platform.TouchStep
import java.security.SecureRandom
import java.util.concurrent.atomic.AtomicBoolean

/**
 * [NearbyTouch] over Bluetooth LE, for phones without NFC (ADR 0068). While
 * the calling screen is shown, each phone advertises a random tag and scans
 * for others; the phone with the smaller tag dials the one close to it and
 * they swap their touch payloads in chunks. Nothing is kept on the radio.
 */
class BleTouch(private val log: TouchLog = TouchLog.NONE) : NearbyTouch {
    @Composable
    override fun rememberTouch(
        attempt: Int,
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState {
        val activity = LocalActivity.current as? ComponentActivity
        val adapter = remember(activity) {
            activity?.getSystemService(BluetoothManager::class.java)?.adapter
        }
        if (activity == null || adapter == null || !activity.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE)) {
            return TouchState.MISSING
        }
        var granted by remember { mutableStateOf(hasPermissions(activity)) }
        val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { result ->
            granted = result.values.all { it }
        }
        // Asked when the screen opens; a refusal shows NEEDS_PERMISSION, and
        // each new attempt (Start touch) asks again (manual case T25,
        // e2e/one-phone/bluetooth-permission.yaml).
        LaunchedEffect(granted, attempt) {
            if (!granted) ask.launch(permissions())
        }
        val give by rememberUpdatedState(mine)
        val take by rememberUpdatedState(onTheirs)
        val fail by rememberUpdatedState(onProblem)
        // Bluetooth switched on or off while the screen is shown (manual case
        // T24): read from the adapter itself, whatever the broadcast says.
        var on by remember(adapter) { mutableStateOf(adapter.isEnabled) }
        DisposableEffect(activity, adapter) {
            val switched = object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) {
                    on = adapter.isEnabled
                }
            }
            activity.registerReceiver(switched, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED))
            on = adapter.isEnabled
            onDispose { activity.unregisterReceiver(switched) }
        }
        if (!granted) return TouchState.NEEDS_PERMISSION
        // Off: the session below leaves the composition, which closes it; on
        // again, a new one opens.
        if (!on) return TouchState.SWITCHED_OFF
        DisposableEffect(activity, adapter, attempt) {
            val screen = BleScreen(activity, adapter, { give() }, { take(it) }, { fail(it) }, log)
            screen.open()
            onDispose { screen.close() }
        }
        return TouchState.READY
    }
}

/**
 * Runs [step], ignoring Android's complaint that Bluetooth is off: stopping
 * what Bluetooth already stopped is done.
 */
internal inline fun quietly(step: () -> Unit) {
    try {
        step()
    } catch (_: IllegalStateException) {
        // "BT Adapter is not turned ON" (Android 9): nothing left to stop.
    }
}

/** The permissions the phone's version asks for (ADR 0068 point 7). */
internal fun permissions(): Array<String> =
    if (Build.VERSION.SDK_INT >= 31) {
        arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_ADVERTISE, Manifest.permission.BLUETOOTH_CONNECT)
    } else {
        arrayOf(Manifest.permission.ACCESS_FINE_LOCATION) // scanning needs it before Android 12
    }

internal fun hasPermissions(context: Context): Boolean =
    permissions().all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

/** One shown screen that can be touched over Bluetooth. */
@SuppressLint("MissingPermission") // asked for by BleTouch before this runs
internal class BleScreen(
    private val context: Context,
    private val adapter: BluetoothAdapter,
    private val mine: () -> ByteArray?,
    private val onTheirs: (ByteArray) -> Unit,
    private val onProblem: (TouchProblem) -> Unit,
    private val log: TouchLog = TouchLog.NONE,
) {
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var lossNotedAt = 0L
    @Volatile private var failedAt = 0L // the last failed dial, for RETRY_AFTER_MS
    private val swap = OneSwap()
    private val tag = Tag.of(ByteArray(TAG_BYTES).also { SecureRandom().nextBytes(it) })
    private val lock = Any()
    private val nearby = Nearby { SystemClock.elapsedRealtime() } // under lock
    private val devices = HashMap<Tag, BluetoothDevice>() // under lock
    private val exchanging = AtomicBoolean(false)
    @Volatile private var said: TouchProblem? = null // the last closeness problem shown
    private var advertiser: BluetoothLeAdvertiser? = null
    private val advertising = object : AdvertiseCallback() {
        override fun onStartFailure(errorCode: Int) = log.note(TouchStep.ADVERT_FAILED, errorCode.toLong())
    }
    private var scanner: BluetoothLeScanner? = null
    private var server: BluetoothGattServer? = null
    private var dialled: BluetoothGatt? = null
    @Volatile private var closed = false

    private val scan = object : ScanCallback() {
        override fun onScanFailed(errorCode: Int) = log.note(TouchStep.SCAN_FAILED, errorCode.toLong())

        override fun onScanResult(callbackType: Int, result: ScanResult) {
            val advert = readAdvert(result.scanRecord?.getServiceData(ParcelUuid(BLE_ADVERT))) ?: return
            if (advert.tag == tag) return
            val (notice, loudest) = synchronized(lock) {
                nearby.heard(advert, result.rssi)
                devices[advert.tag] = result.device
                nearby.notice() to nearby.loudest()
            }
            val now = SystemClock.elapsedRealtime()
            if (loudest != null && now - lossNotedAt >= LOSS_NOTE_EVERY_MS) {
                lossNotedAt = now
                log.note(TouchStep.LOSS, loudest.toLong())
            }
            // Said once each time it changes, not for every advert (ADR 0068 point 3).
            if (notice != said) {
                said = notice
                when (notice) {
                    TouchProblem.TOO_FAR -> log.note(TouchStep.TOO_FAR, loudest?.toLong())
                    TouchProblem.CROWDED -> log.note(TouchStep.CROWDED, null)
                    else -> {}
                }
                if (notice != null) main.post { if (!closed) onProblem(notice) }
            }
            maybeDial()
        }
    }

    // Serves one exchange at a time: a dialling phone writes its frame, then reads ours.
    private val answer = object : BluetoothGattServerCallback() {
        private val assembling = HashMap<BluetoothDevice, Assembler>()
        private val outgoing = HashMap<BluetoothDevice, ByteArray>()
        private val indexes = HashMap<BluetoothDevice, Int>()

        // The dialler's payload, handed over only once it has read ours whole:
        // a swap that breaks half way leaves both phones as they were.
        private val waiting = HashMap<BluetoothDevice, ByteArray>()

        override fun onCharacteristicWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            characteristic: BluetoothGattCharacteristic,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray,
        ) {
            var ok = true
            when (characteristic.uuid) {
                BLE_SEND -> ok = receive(device, value)
                BLE_GET -> {
                    val i = indexOf(value)
                    if (i == null) ok = false else indexes[device] = i
                }
            }
            if (responseNeeded) server?.sendResponse(device, requestId, if (ok) 0 else 0x80, 0, null)
        }

        override fun onCharacteristicReadRequest(
            device: BluetoothDevice,
            requestId: Int,
            offset: Int,
            characteristic: BluetoothGattCharacteristic,
        ) {
            val all = outgoing[device]
            val i = indexes[device]
            val data = if (all != null && i != null && i < chunks(all.size)) chunk(all, i) else null
            server?.sendResponse(device, requestId, if (data != null) 0 else 0x80, 0, data)
            if (all != null && i == chunks(all.size) - 1) {
                waiting.remove(device)?.takeIf { swap.take() }?.let { theirs ->
                    log.note(TouchStep.SWAPPED, null)
                    main.post { if (!closed) onTheirs(theirs) }
                }
            }
        }

        override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) {
            if (newState == BluetoothProfile.STATE_DISCONNECTED) {
                assembling.remove(device)
                outgoing.remove(device)
                indexes.remove(device)
                waiting.remove(device)
                exchanging.set(false)
            }
        }

        /** One chunk of the dialler's frame. The whole frame is checked, then ours is made ready. */
        private fun receive(device: BluetoothDevice, value: ByteArray): Boolean {
            val i = indexOf(value) ?: return false
            val assembler = assembling.getOrPut(device) { Assembler() }
            if (!assembler.add(i, value.copyOfRange(2, value.size))) {
                log.note(TouchStep.REFUSED, 3)
                return false.also { exchanging.set(false) }
            }
            if (!assembler.done()) return true
            val theirs = assembler.whole()
            assembling.remove(device)
            // A little more loss than the dialler allows (ANSWER_MARGIN_DB): the
            // two phones hear each other a few dB apart.
            val closeOnly = synchronized(lock) { nearby.closest(MAX_PATH_LOSS + ANSWER_MARGIN_DB) }
            if (theirs == null || closeOnly !is Closest.One || closeOnly.tag != theirs.tag || !iDialled(theirs.tag)) {
                log.note(TouchStep.REFUSED, if (theirs == null) 3 else 1)
                exchanging.set(false)
                return false
            }
            val payload = if (swap.done) null else mine()
            if (payload == null) { // refused, as over NFC while emoji are compared
                log.note(TouchStep.REFUSED, 2)
                exchanging.set(false)
                return false
            }
            outgoing[device] = frame(tag, payload)
            waiting[device] = theirs.payload
            log.note(TouchStep.ANSWERED, null)
            return true
        }

        private fun iDialled(theirs: Tag) = !iDial(tag, theirs)
    }

    fun open() {
        val manager = context.getSystemService(BluetoothManager::class.java)
        server = manager?.openGattServer(context, answer)?.also { s ->
            val service = BluetoothGattService(BLE_SERVICE, BluetoothGattService.SERVICE_TYPE_PRIMARY)
            service.addCharacteristic(
                BluetoothGattCharacteristic(BLE_SEND, BluetoothGattCharacteristic.PROPERTY_WRITE, BluetoothGattCharacteristic.PERMISSION_WRITE),
            )
            service.addCharacteristic(
                BluetoothGattCharacteristic(
                    BLE_GET,
                    BluetoothGattCharacteristic.PROPERTY_READ or BluetoothGattCharacteristic.PROPERTY_WRITE,
                    BluetoothGattCharacteristic.PERMISSION_READ or BluetoothGattCharacteristic.PERMISSION_WRITE,
                ),
            )
            s.addService(service)
        }
        advertiser = adapter.bluetoothLeAdvertiser?.also { a ->
            val settings = AdvertiseSettings.Builder()
                .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_LOW_LATENCY)
                .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_LOW) // the lowest power: close phones only
                .setConnectable(true)
                .build()
            val data = AdvertiseData.Builder()
                .setIncludeDeviceName(false)
                .addServiceData(ParcelUuid(BLE_ADVERT), advertData(tag, TX_LOW_DBM))
                .build()
            a.startAdvertising(settings, data, advertising)
        }
        log.note(TouchStep.OPENED, null)
        scanner = adapter.bluetoothLeScanner?.also { s ->
            val filter = ScanFilter.Builder().setServiceData(ParcelUuid(BLE_ADVERT), byteArrayOf(BLE_VERSION)).build()
            s.startScan(listOf(filter), ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(), scan)
        }
    }

    fun close() {
        closed = true
        // The same callback that started it: Android stops nothing for another
        // one, and the advert then outlived the screen (found on phones,
        // 2026-12-18: old tags piled up and the other phone saw a crowd).
        // Each on its own: with Bluetooth already off, Android 9 throws from
        // stopScan (a crash on a phone, 2026-12-18), and the rest must still close.
        quietly { advertiser?.stopAdvertising(advertising) }
        quietly { scanner?.stopScan(scan) }
        quietly { dialled?.disconnect() }
        quietly { dialled?.close() }
        quietly { server?.close() }
        synchronized(lock) { devices.clear() }
        log.note(TouchStep.CLOSED, null)
    }

    /** The phone with the smaller tag, when exactly one is close, dials it. */
    private fun maybeDial() {
        if (closed || exchanging.get() || swap.done || SystemClock.elapsedRealtime() - failedAt < RETRY_AFTER_MS) return
        val pick = synchronized(lock) { nearby.closest() } as? Closest.One ?: return
        if (!iDial(tag, pick.tag) || !exchanging.compareAndSet(false, true)) return
        val device = synchronized(lock) { devices[pick.tag] }
        val payload = mine()
        if (device == null || payload == null) {
            exchanging.set(false)
            return
        }
        // One connection at a time: an earlier one that ended badly is closed, not leaked.
        dialled?.close()
        log.note(TouchStep.DIAL, null)
        val dialer = Dialer(pick.tag, frame(tag, payload))
        dialled = device.connectGatt(context, false, dialer, BluetoothDevice.TRANSPORT_LE)?.also { dialer.started(it) }
            ?: run { exchanging.set(false); null }
    }

    /**
     * The dialling phone's side: connect, ask for a bigger MTU, write our
     * chunks, then read theirs chunk by chunk. One step at a time.
     */
    private inner class Dialer(private val them: Tag, private val ours: ByteArray) : BluetoothGattCallback() {
        private var sent = 0
        private var reading = 0
        private val theirs = Assembler()
        private var send: BluetoothGattCharacteristic? = null
        private var get: BluetoothGattCharacteristic? = null
        private var finished = false
        private val steps = DialSteps()

        /**
         * A step Android never answers (seen on Android 9: no MTU callback on
         * a link that already has it) must not leave this phone dialling
         * forever: after [DIAL_LIMIT_MS] the dial ends and the next advert
         * starts a new one.
         */
        fun started(gatt: BluetoothGatt) {
            main.postDelayed({
                if (!steps.isOver) {
                    log.note(TouchStep.DIAL_TIMED_OUT, null)
                    fail(gatt, TouchProblem.BROKEN)
                }
            }, DIAL_LIMIT_MS)
        }

        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
            when {
                status != BluetoothGatt.GATT_SUCCESS -> fail(gatt, TouchProblem.BROKEN, status)
                newState == BluetoothProfile.STATE_CONNECTED -> {
                    log.note(TouchStep.CONNECTED, null)
                    gatt.requestMtu(WANTED_MTU)
                    // No answer about the MTU: go on with the link's own (checked when writing).
                    main.postDelayed({ if (steps.discoverNow()) { log.note(TouchStep.MTU_WAIT_OVER, null); discoverNow(gatt) } }, MTU_WAIT_MS)
                }
                newState == BluetoothProfile.STATE_DISCONNECTED -> fail(gatt, TouchProblem.BROKEN)
            }
        }

        override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS || mtu - 3 < CHUNK + 2) return fail(gatt, TouchProblem.BROKEN, status)
            log.note(TouchStep.MTU, mtu.toLong())
            main.post { if (steps.discoverNow()) discoverNow(gatt) }
        }

        private fun discoverNow(gatt: BluetoothGatt) {
            if (!gatt.discoverServices()) fail(gatt, TouchProblem.BROKEN)
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            val service = gatt.getService(BLE_SERVICE)
            send = service?.getCharacteristic(BLE_SEND)
            get = service?.getCharacteristic(BLE_GET)
            if (status != BluetoothGatt.GATT_SUCCESS || send == null || get == null) {
                log.note(TouchStep.NO_SERVICE, status.toLong())
                return fail(gatt, TouchProblem.NOT_READY)
            }
            log.note(TouchStep.SERVICES, null)
            sendNext(gatt)
        }

        @Suppress("DEPRECATION")
        private fun sendNext(gatt: BluetoothGatt) {
            val c = send ?: return
            if (sent >= chunks(ours.size)) {
                log.note(TouchStep.SENT, sent.toLong())
                return askNext(gatt)
            }
            c.value = indexBytes(sent) + chunk(ours, sent)
            c.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
            if (!gatt.writeCharacteristic(c)) fail(gatt, TouchProblem.BROKEN)
        }

        @Suppress("DEPRECATION")
        private fun askNext(gatt: BluetoothGatt) {
            val c = get ?: return
            c.value = indexBytes(reading)
            if (!gatt.writeCharacteristic(c)) fail(gatt, TouchProblem.BROKEN)
        }

        override fun onCharacteristicWrite(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS) return fail(gatt, TouchProblem.BROKEN, status)
            if (characteristic.uuid == BLE_SEND) {
                sent++
                sendNext(gatt)
            } else {
                gatt.readCharacteristic(characteristic)
            }
        }

        @Suppress("DEPRECATION")
        override fun onCharacteristicRead(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS || !theirs.add(reading, characteristic.value ?: ByteArray(0))) {
                return fail(gatt, TouchProblem.BROKEN, status)
            }
            reading++
            if (!theirs.done()) return askNext(gatt)
            val frame = theirs.whole()
            if (frame == null || frame.tag != them) return fail(gatt, TouchProblem.BROKEN)
            log.note(TouchStep.GOT, frame.payload.size.toLong())
            if (!finished && swap.take()) {
                finished = true
                log.note(TouchStep.SWAPPED, null)
                main.post { if (!closed) onTheirs(frame.payload) }
            }
            fail(gatt, null) // done: drop the connection, without a problem
        }

        private fun fail(gatt: BluetoothGatt, why: TouchProblem?, status: Int? = null) {
            if (!steps.end()) return // disconnecting makes Android report the drop too
            if (why != null) {
                failedAt = SystemClock.elapsedRealtime()
                log.note(TouchStep.DIAL_FAILED, status?.toLong())
            }
            gatt.disconnect()
            gatt.close()
            exchanging.set(false)
            if (why != null && !finished) main.post { if (!closed) onProblem(why) }
        }
    }
}
