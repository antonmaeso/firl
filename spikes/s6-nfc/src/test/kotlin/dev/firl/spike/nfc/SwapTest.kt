package dev.firl.spike.nfc

import java.io.IOException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class SwapTest {
    private val card = Card { 0 }
    private val sid = ByteArray(8) { it.toByte() }
    private fun run(send: (ByteArray) -> ByteArray) = read(send, sid, { 0 }) {}

    @Test fun bothSidesFinish() {
        var longest = 0
        run { c -> card.answer(c).also { longest = maxOf(longest, c.size, it.size) } }
        assertTrue(card.done)
        assertEquals(STEPS.size, card.took.size)
        assertEquals("0001020304050607", card.sid)
        assertTrue("fits short APDUs: $longest", longest <= 258)
    }

    @Test fun aLostLinkStartsOver() {
        var left = 9
        assertThrows(IOException::class.java) { run { c -> if (left-- == 0) throw IOException("lost") else card.answer(c) } }
        assertFalse(card.done)
        run(card::answer)
        assertTrue(card.done)
    }

    @Test fun changedDataIsNoticedEitherWay() {
        assertThrows(Refused::class.java) {
            run { c -> card.answer(if (c[1].toInt() == SWAP) c.clone().also { it[5] = (it[5] + 1).toByte() } else c) }
        }
        assertThrows(Refused::class.java) {
            run { c -> card.answer(c).also { if (c[1].toInt() == SWAP) it[0] = (it[0] + 1).toByte() } }
        }
        assertFalse(card.done)
    }

    @Test fun nonsenseIsRefused() {
        assertArrayEquals(NO, card.answer(byteArrayOf(0x80.toByte(), 1, 0, 0, 0)))
        card.answer(select())
        for (bad in listOf("", "80", "8001000001", "800200000100", "8003000000", "8004000000", "80010000ff01", "8001000510" + "00".repeat(17))) {
            assertArrayEquals(bad, NO, card.answer(bad.chunked(2).map { it.toInt(16).toByte() }.toByteArray()))
        }
        assertThrows(Refused::class.java) { run { NO } }
        assertThrows(Refused::class.java) { run { ByteArray(0) } }
    }
}
