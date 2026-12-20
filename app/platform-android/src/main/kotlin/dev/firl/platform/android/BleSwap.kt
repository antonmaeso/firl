package dev.firl.platform.android

import dev.firl.platform.TouchProblem

import java.util.UUID

// Meeting over Bluetooth LE up close, without Android (ADR 0068). An advert
// says "a firl phone is meeting" with a random tag and its transmit power.
// Only phones whose signal lost little on the way count as close. The phone
// with the smaller tag dials the other and swaps frames over two GATT
// characteristics, in chunks, since one write or read holds a few hundred
// bytes at most.
//
// Like the NFC swap, this only carries bytes: who sent them, and whether
// they can be trusted, is for the core's handshake and the emoji.

/** firl's advert, a 16-bit service data id (a 128-bit one doesn't fit an advert). */
internal val BLE_ADVERT: UUID = UUID.fromString("0000f1a7-0000-1000-8000-00805f9b34fb")

/** The GATT service the dialled phone runs. */
internal val BLE_SERVICE: UUID = UUID.fromString("6a1f3c2e-5b7d-4e89-a0c4-f1d2e3b4a5c6")

/** Written by the dialling phone: [index (2 bytes)] + a chunk of its frame, in order. */
internal val BLE_SEND: UUID = UUID.fromString("6a1f3c2e-5b7d-4e89-a0c4-f1d2e3b4a5c7")

/** Written with an index, then read: the answering phone's chunk with that index. */
internal val BLE_GET: UUID = UUID.fromString("6a1f3c2e-5b7d-4e89-a0c4-f1d2e3b4a5c8")

/** Format of the advert and of the frame. */
internal const val BLE_VERSION: Byte = 1

/** Bytes in a tag: new each time the screen starts listening. */
internal const val TAG_BYTES = 4

/** What a frame adds to the payload: version, tag, 2-byte length. */
internal const val FRAME_HEAD = 1 + TAG_BYTES + 2

/** Far more than a meeting code; a limit on what a stranger can make us keep. */
internal const val MAX_BYTES = 4096

/** At most a frame this big is kept from a stranger (the payload limit is the NFC one). */
internal const val MAX_FRAME = FRAME_HEAD + MAX_BYTES

/** Data per chunk: fits the 244 bytes left after the 247-byte MTU asked for, with the index. */
internal const val CHUNK = 180

/** The MTU the dialling phone asks for. Below CHUNK + 5 the exchange is refused. */
internal const val WANTED_MTU = 247

/** The transmit power the advert declares: Android's "low" level, in dBm. */
internal const val TX_LOW_DBM = -15

/**
 * Most signal a phone may lose on the way and still be "close": 10 cm, the
 * user's limit (ADR 0068 point 3). Measured 2026-12-18 (SM-A055F and
 * BV9800Pro): 14–20 dB back to back, 45–48 dB at 10 cm.
 */
internal const val MAX_PATH_LOSS = 50

/**
 * How much more loss the dialled phone accepts than the dialler: two phones
 * hear each other a few dB apart, and with the same limit on both sides the
 * dialled one refused phones the dialler had found close. The dialler keeps
 * the strict limit.
 */
internal const val ANSWER_MARGIN_DB = 6

/** How often the loudest phone's path loss goes to the debug log while phones are heard. */
internal const val LOSS_NOTE_EVERY_MS = 2_000L

/** After a failed dial, the dialler waits this long before the next: Android needs the old link gone. */
internal const val RETRY_AFTER_MS = 1_000L

/** Readings older than this are forgotten. */
internal const val NEAR_WINDOW_MS = 3_000L

/** The longest one dial may take before it is dropped and tried again (ADR 0068). */
internal const val DIAL_LIMIT_MS = 10_000L

/** How long the dialler waits for Android's MTU answer before going on without it. */
internal const val MTU_WAIT_MS = 1_500L

/** A phone counts as close only after this many readings in the window. */
internal const val MIN_READINGS = 2

/** A random tag, as bytes: it stands for nothing but "the phone that sent this advert". */
internal class Tag private constructor(private val bytes: ByteArray) : Comparable<Tag> {
    /** Unsigned, byte by byte: both phones order two tags the same way. */
    override fun compareTo(other: Tag): Int {
        for (i in 0 until TAG_BYTES) {
            val c = (bytes[i].toInt() and 0xff).compareTo(other.bytes[i].toInt() and 0xff)
            if (c != 0) return c
        }
        return 0
    }

    override fun equals(other: Any?) = other is Tag && bytes.contentEquals(other.bytes)

    override fun hashCode() = bytes.contentHashCode()

    fun array(): ByteArray = bytes.copyOf()

    companion object {
        fun of(b: ByteArray): Tag {
            require(b.size == TAG_BYTES)
            return Tag(b.copyOf())
        }
    }
}

/** What a firl phone that is meeting advertises. */
internal data class Advert(val tag: Tag, val txPowerDbm: Int)

/** The service data of an advert: version, tag, transmit power (signed dBm). */
internal fun advertData(tag: Tag, txPowerDbm: Int): ByteArray =
    byteArrayOf(BLE_VERSION) + tag.array() + txPowerDbm.coerceIn(-127, 127).toByte()

/**
 * Reads an advert's service data; null if it isn't one of ours. An iPhone
 * can't send service data: its format gets a parser beside this one (Phase 9).
 */
internal fun readAdvert(serviceData: ByteArray?): Advert? {
    if (serviceData == null || serviceData.size != 2 + TAG_BYTES || serviceData[0] != BLE_VERSION) return null
    return Advert(Tag.of(serviceData.copyOfRange(1, 1 + TAG_BYTES)), serviceData[1 + TAG_BYTES].toInt())
}

/** The phone with the smaller tag dials. Equal tags meet nobody: the next attempt draws new ones. */
internal fun iDial(mine: Tag, theirs: Tag): Boolean = mine < theirs

/** Version, tag, 2-byte length, payload. */
internal fun frame(tag: Tag, payload: ByteArray): ByteArray {
    require(payload.size in 1..MAX_BYTES)
    return byteArrayOf(BLE_VERSION) + tag.array() + byteArrayOf((payload.size shr 8).toByte(), payload.size.toByte()) + payload
}

/** A frame read back: whose, and what. */
internal class Frame(val tag: Tag, val payload: ByteArray)

/** Null unless [b] is exactly one well-formed frame. */
internal fun readFrame(b: ByteArray): Frame? {
    val total = frameSize(b) ?: return null
    if (b.size != total) return null
    return Frame(Tag.of(b.copyOfRange(1, 1 + TAG_BYTES)), b.copyOfRange(FRAME_HEAD, b.size))
}

/** How long the frame that starts with [b] is, once its head has arrived; null while unknown or not a frame. */
internal fun frameSize(b: ByteArray): Int? {
    if (b.size < FRAME_HEAD || b[0] != BLE_VERSION) return null
    val length = ((b[1 + TAG_BYTES].toInt() and 0xff) shl 8) or (b[2 + TAG_BYTES].toInt() and 0xff)
    if (length !in 1..MAX_BYTES) return null
    return FRAME_HEAD + length
}

/** How many chunks a frame of [size] bytes takes. */
internal fun chunks(size: Int): Int = (size + CHUNK - 1) / CHUNK

/** Chunk [i] of [all]: empty past the end. */
internal fun chunk(all: ByteArray, i: Int): ByteArray =
    all.copyOfRange(minOf(i * CHUNK, all.size), minOf((i + 1) * CHUNK, all.size))

/** A 2-byte chunk index, big-endian. */
internal fun indexBytes(i: Int): ByteArray = byteArrayOf((i shr 8).toByte(), i.toByte())

/** The index a write starts with, or null if it's too short. */
internal fun indexOf(b: ByteArray): Int? =
    if (b.size < 2) null else ((b[0].toInt() and 0xff) shl 8) or (b[1].toInt() and 0xff)

/**
 * A frame as its chunks arrive, in order. Refuses a chunk out of order and
 * anything bigger than [MAX_FRAME].
 */
internal class Assembler {
    private var bytes = ByteArray(0)
    private var expected = 0

    /** False if this chunk doesn't follow on: the exchange is broken. */
    fun add(index: Int, data: ByteArray): Boolean {
        if (index != expected || bytes.size + data.size > MAX_FRAME) return false
        bytes += data
        expected++
        return true
    }

    /** The whole frame, once every byte it promised has arrived. */
    fun whole(): Frame? = frameSize(bytes)?.takeIf { bytes.size >= it }?.let { readFrame(bytes.copyOf(it)) }

    /** Whether the frame is complete, whether or not it is valid. */
    fun done(): Boolean = frameSize(bytes)?.let { bytes.size >= it } == true
}

/** What the readings say about who is close. */
internal sealed interface Closest {
    /** No firl phone seen. */
    data object Nobody : Closest

    /** Some in range, none held close. */
    data object TooFar : Closest

    /** More than one close: meet nobody. */
    data object Crowded : Closest

    /** Exactly one phone is close. */
    data class One(val tag: Tag) : Closest
}

/**
 * Which firl phones are close, from their adverts (ADR 0068 point 3). Path
 * loss = the power the advert says it was sent with, minus the power it
 * arrived with. Not thread-safe: the caller locks around it.
 */
internal class Nearby(private val now: () -> Long) {
    private val seen = HashMap<Tag, ArrayDeque<Pair<Long, Int>>>()

    /** An advert from [advert] arrived with [rssi] dBm. */
    fun heard(advert: Advert, rssi: Int) {
        val at = now()
        seen.getOrPut(advert.tag) { ArrayDeque() }.addLast(at to (advert.txPowerDbm - rssi))
        forgetOld(at)
    }

    /** Is the phone with [tag] close now? */
    fun isClose(tag: Tag, limit: Int = MAX_PATH_LOSS): Boolean {
        forgetOld(now())
        val losses = seen[tag]?.map { it.second } ?: return false
        return losses.size >= MIN_READINGS && median(losses) <= limit
    }

    /**
     * What to tell the person, if anything: [TouchProblem.CROWDED] when more
     * than one phone is close, [TouchProblem.TOO_FAR] when phones were heard
     * often enough to judge and none is close (one reading says nothing yet).
     */
    fun notice(): TouchProblem? = when (closest()) {
        Closest.Crowded -> TouchProblem.CROWDED
        Closest.TooFar -> if (seen.values.any { it.size >= MIN_READINGS }) TouchProblem.TOO_FAR else null
        else -> null
    }

    /** The smallest path loss (median, dB) of a phone heard often enough to judge; null if none. */
    fun loudest(): Int? {
        forgetOld(now())
        return seen.values.filter { it.size >= MIN_READINGS }.minOfOrNull { r -> median(r.map { it.second }) }
    }

    /** The one close phone, if there is exactly one. */
    fun closest(limit: Int = MAX_PATH_LOSS): Closest {
        forgetOld(now())
        if (seen.isEmpty()) return Closest.Nobody
        val close = seen.keys.filter { isClose(it, limit) }
        return when (close.size) {
            0 -> Closest.TooFar
            1 -> Closest.One(close.single())
            else -> Closest.Crowded
        }
    }

    private fun forgetOld(at: Long) {
        val it = seen.values.iterator()
        while (it.hasNext()) {
            val readings = it.next()
            while (readings.isNotEmpty() && at - readings.first().first > NEAR_WINDOW_MS) readings.removeFirst()
            if (readings.isEmpty()) it.remove()
        }
    }

    private fun median(xs: List<Int>): Int {
        val s = xs.sorted()
        return if (s.size % 2 == 1) s[s.size / 2] else (s[s.size / 2 - 1] + s[s.size / 2]) / 2
    }
}

/**
 * The order of one dial's steps (ADR 0068), apart from Android: services are
 * looked up once, after the MTU answer or, if Android never gives one (seen
 * on Android 9), after [MTU_WAIT_MS]; and the dial ends once, by finishing,
 * failing or reaching [DIAL_LIMIT_MS], so a stuck step can't keep the phone
 * dialling forever.
 */
internal class DialSteps {
    private var discovered = false
    private var ended = false

    /** Whether to look up the services now: true only the first time, and not after the end. */
    @Synchronized
    fun discoverNow(): Boolean {
        if (discovered || ended) return false
        discovered = true
        return true
    }

    /** Whether this ends the dial: true only the first time. */
    @Synchronized
    fun end(): Boolean {
        if (ended) return false
        ended = true
        return true
    }

    /** The time limit came: whether it ends the dial now (it hadn't ended yet). */
    fun timeUp(): Boolean = end()

    /** Whether the dial has ended. */
    @get:Synchronized val isOver: Boolean get() = ended
}

/**
 * One swap per attempt (ADR 0068 point 12): phones held together would
 * otherwise swap again and again, each swap a new meeting, and the two
 * phones ended up comparing different ones (phone run 2026-12-18: a second
 * swap 13 s after the first, while the handshake was still on its way).
 * A new attempt (Start touch, or the Meet screen after a meeting ended)
 * opens a new screen, with a new one of these.
 */
internal class OneSwap {
    @Volatile var done = false
        private set

    /** True the first time: this swap may go ahead; false after. */
    @Synchronized
    fun take(): Boolean = !done.also { done = true }
}
