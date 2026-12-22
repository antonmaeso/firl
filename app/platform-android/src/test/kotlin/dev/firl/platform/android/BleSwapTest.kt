package dev.firl.platform.android

import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import dev.firl.platform.TouchProblem
import org.junit.jupiter.api.Test

class BleSwapTest {
    private val ann = Tag.of(byteArrayOf(1, 2, 3, 4))
    private val bob = Tag.of(byteArrayOf(9, 9, 9, 9))
    private val payload = ByteArray(389) { it.toByte() }

    @Test
    fun advertRoundTripsAndForeignDataIsIgnored() {
        val advert = readAdvert(advertData(ann, -15))
        assertEquals(Advert(ann, -15), advert)
        assertNull(readAdvert(null))
        assertNull(readAdvert(byteArrayOf(2, 1, 2, 3, 4, 0))) // another version
        assertNull(readAdvert(byteArrayOf(1, 1, 2, 3))) // too short
    }

    @Test
    fun theSmallerTagDials() {
        assertTrue(iDial(ann, bob))
        assertFalse(iDial(bob, ann))
        assertFalse(iDial(ann, ann), "equal tags meet nobody")
    }

    @Test
    fun aFrameRoundTripsAndDamagedOnesAreRefused() {
        val f = frame(ann, payload)
        val back = assertIs<Frame>(readFrame(f))
        assertEquals(ann, back.tag)
        assertContentEquals(payload, back.payload)
        assertNull(readFrame(f.copyOf(f.size - 1)), "cut short")
        assertNull(readFrame(f + 0), "too long")
        assertNull(readFrame(f.copyOf().also { it[0] = 2 }), "another version")
        assertNull(readFrame(byteArrayOf(1, 1, 2, 3, 4, 0, 0)), "empty payload")
    }

    @Test
    fun chunksReassembleInOrderOnly() {
        val f = frame(bob, payload)
        val a = Assembler()
        for (i in 0 until chunks(f.size)) {
            val c = chunk(f, i)
            assertTrue(a.add(i, c))
        }
        assertTrue(a.done())
        assertContentEquals(payload, assertIs<Frame>(a.whole()).payload)

        val wrong = Assembler()
        assertTrue(wrong.add(0, chunk(f, 0)))
        assertFalse(wrong.add(2, chunk(f, 2)), "a chunk skipped")
        assertFalse(Assembler().apply { add(0, chunk(f, 0)) }.add(0, chunk(f, 0)), "a chunk repeated")
    }

    @Test
    fun indexesGoBothWays() {
        assertContentEquals(byteArrayOf(1, 44), indexBytes(300))
        assertEquals(300, indexOf(indexBytes(300)))
        assertNull(indexOf(byteArrayOf(1)))
    }

    @Test
    fun onlyPhonesHeldClosePass() {
        var now = 0L
        val near = Nearby { now }
        near.heard(Advert(ann, -15), rssi = -40) // loss 25 dB: close
        assertTrue(near.isClose(ann).not(), "one reading isn't enough")
        near.heard(Advert(ann, -15), rssi = -41)
        assertTrue(near.isClose(ann))
        assertEquals(Closest.One(ann), near.closest())

        near.heard(Advert(bob, -15), rssi = -80) // 65 dB: far
        near.heard(Advert(bob, -15), rssi = -82)
        assertEquals(Closest.One(ann), near.closest(), "a far phone doesn't make it crowded")

        now += NEAR_WINDOW_MS + 1 // the far readings age out
        near.heard(Advert(ann, -15), rssi = -41)
        near.heard(Advert(ann, -15), rssi = -41)
        near.heard(Advert(bob, -15), rssi = -45)
        near.heard(Advert(bob, -15), rssi = -45)
        assertEquals(Closest.Crowded, near.closest())

        now += NEAR_WINDOW_MS + 1
        assertEquals(Closest.Nobody, near.closest(), "old readings are forgotten")
    }

    @Test
    fun tenCentimetresPassesAndFurtherDoesNot() {
        var now = 0L
        val near = Nearby { now }
        // Path losses measured on two phones, 2026-12-18.
        near.heard(Advert(ann, -15), rssi = -15 - 48) // 10 cm
        near.heard(Advert(ann, -15), rssi = -15 - 46)
        assertTrue(near.isClose(ann), "10 cm meets")
        now += NEAR_WINDOW_MS + 1
        near.heard(Advert(ann, -15), rssi = -15 - 56) // further away
        near.heard(Advert(ann, -15), rssi = -15 - 57)
        assertFalse(near.isClose(ann), "further doesn't")
    }

    @Test
    fun aFarPhoneIsTooFar() {
        var now = 0L
        val near = Nearby { now }
        near.heard(Advert(ann, 0), rssi = -90)
        near.heard(Advert(ann, 0), rssi = -90)
        assertEquals(Closest.TooFar, near.closest())
    }

    @Test
    fun theScreenIsToldWhenPhonesAreTooFarOrCrowded() {
        var now = 0L
        val near = Nearby { now }
        assertNull(near.notice(), "nobody heard")
        near.heard(Advert(ann, -15), rssi = -80)
        assertNull(near.notice(), "one reading can't tell yet")
        near.heard(Advert(ann, -15), rssi = -80)
        assertEquals(TouchProblem.TOO_FAR, near.notice())
        near.heard(Advert(ann, -15), rssi = -33)
        near.heard(Advert(ann, -15), rssi = -33)
        near.heard(Advert(ann, -15), rssi = -33)
        assertNull(near.notice(), "held close (18 dB, as measured on two phones 2026-12-18)")
        near.heard(Advert(bob, -15), rssi = -35)
        near.heard(Advert(bob, -15), rssi = -35)
        assertEquals(TouchProblem.CROWDED, near.notice())
    }

    /** The bug seen on Android 9 (2026-12-18): no MTU answer left the phone dialling forever. */
    @Test
    fun aDialWithoutAnMtuAnswerStillGoesOnAndAStuckDialEnds() {
        val steps = DialSteps()
        // No onMtuChanged: the wait runs out and services are looked up anyway.
        assertTrue(steps.discoverNow())
        // A late MTU answer doesn't look them up twice.
        assertFalse(steps.discoverNow())
        // Stuck after that: the time limit ends the dial, once.
        assertTrue(steps.timeUp())
        assertTrue(steps.isOver)
        assertFalse(steps.end(), "Android reporting the drop afterwards ends nothing again")
    }

    @Test
    fun aFinishedDialIgnoresItsTimeLimit() {
        val steps = DialSteps()
        assertTrue(steps.discoverNow())
        assertTrue(steps.end()) // finished
        assertFalse(steps.timeUp())
        assertFalse(steps.discoverNow(), "nothing more after the end")
    }

    /** Two phones hear each other a few dB apart: the dialled one must not refuse a dial the dialler found close. */
    @Test
    fun theDialledPhoneAllowsAFewDbMore() {
        var now = 0L
        val near = Nearby { now }
        val justOver = MAX_PATH_LOSS + 3 // what the dialled phone measured
        near.heard(Advert(ann, 0), rssi = -justOver)
        near.heard(Advert(ann, 0), rssi = -justOver)
        assertEquals(Closest.TooFar, near.closest(), "the dialler's own limit")
        assertEquals(Closest.One(ann), near.closest(MAX_PATH_LOSS + ANSWER_MARGIN_DB), "the dialled phone's")
        assertTrue(ANSWER_MARGIN_DB in 1..10, "a margin, not a second, looser rule")
    }

    @Test
    fun theLoudestLossIsForTheDebugLog() {
        var now = 0L
        val near = Nearby { now }
        assertNull(near.loudest())
        near.heard(Advert(ann, -15), rssi = -33)
        assertNull(near.loudest(), "one reading isn't a measurement")
        near.heard(Advert(ann, -15), rssi = -35)
        near.heard(Advert(bob, -15), rssi = -70)
        near.heard(Advert(bob, -15), rssi = -70)
        assertEquals(19, near.loudest()) // ann: median of 18 and 20
        now += NEAR_WINDOW_MS + 1
        assertNull(near.loudest(), "old readings are forgotten")
    }

    @Test
    fun aFailedDialWaitsBeforeTheNextButNotLong() {
        assertTrue(RETRY_AFTER_MS in 500..3_000, "long enough for Android to drop the link, short enough to feel instant")
        assertTrue(DIAL_LIMIT_MS > MTU_WAIT_MS + RETRY_AFTER_MS)
    }

    /** The crash seen on Android 9 (2026-12-18): Bluetooth switched off, then stopScan threw while closing. */
    @Test
    fun closingAfterBluetoothWentOffDoesNotCrash() {
        var after = false
        quietly { throw IllegalStateException("BT Adapter is not turned ON") }
        quietly { after = true }
        assertTrue(after, "the next step still runs")
        assertIs<IllegalArgumentException>(runCatching { quietly { throw IllegalArgumentException() } }.exceptionOrNull())
    }

    /** Phone run 2026-12-18: phones held together swapped twice, and compared two different meetings. */
    @Test
    fun anAttemptSwapsOnce() {
        val swap = OneSwap()
        assertFalse(swap.done)
        assertTrue(swap.take())
        assertTrue(swap.done)
        assertFalse(swap.take(), "a second swap in the same attempt is refused")
    }
}
