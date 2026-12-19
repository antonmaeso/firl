package dev.firl.platform.android

import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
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
    fun aFarPhoneIsTooFar() {
        var now = 0L
        val near = Nearby { now }
        near.heard(Advert(ann, 0), rssi = -90)
        near.heard(Advert(ann, 0), rssi = -90)
        assertEquals(Closest.TooFar, near.closest())
    }
}
