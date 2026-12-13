package dev.firl.platform.android

import java.io.File
import java.io.IOException
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

class TouchSwapTest {
    private val a = ByteArray(389) { it.toByte() }
    private val b = ByteArray(700) { (it * 7).toByte() }
    private val got = mutableListOf<ByteArray>()
    private val card = CardSwap({ b }) { got += it }

    private fun bytes(hex: String) = hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

    @Test
    fun oneTouchSwapsBothWays() {
        var longest = 0
        val theirs = readerSwap(a) { c -> card.answer(c).also { longest = maxOf(longest, c.size, it.size) } }
        assertContentEquals(b, theirs)
        assertContentEquals(a, got.single())
        assertTrue(longest <= 258, "fits short commands: $longest")
        assertEquals(false, card.underWay)
    }

    @Test
    fun aBrokenTouchGivesNothingAndTheNextOneWorks() {
        for (after in 0..5) {
            var left = after
            assertFailsWith<IOException> { readerSwap(a) { c -> if (left-- == 0) throw IOException("lost") else card.answer(c) } }
            assertEquals(0, got.size, "lost after $after")
        }
        readerSwap(a, card::answer)
        assertEquals(1, got.size)
    }

    /** 🔒 Neither phone takes data that changed on the way. */
    @Test
    fun damagedDataIsRefusedByBoth() {
        fun ByteArray.damaged(at: Int) = clone().also { it[at] = (it[at] + 1).toByte() }
        assertFailsWith<IOException> { readerSwap(a) { c -> card.answer(if (c[1].toInt() == SWAP && c.size > 5) c.damaged(5) else c) } }
        assertFailsWith<IOException> { readerSwap(a) { c -> card.answer(c).let { if (c[1].toInt() == SWAP && it.size > 2) it.damaged(0) else it } } }
        assertEquals(0, got.size)
    }

    /** 🔒 A phone that isn't on the Meet screen gives nothing. */
    @Test
    fun aPhoneThatIsntReadyGivesNothing() {
        assertFailsWith<NotReady> { readerSwap(a) { REFUSED } }
        assertFailsWith<NotReady> { readerSwap(a, CardSwap({ null }) { got += it }::answer) }
        assertEquals(0, got.size)
    }

    /** 🔒 Whatever a stranger's reader sends, the card refuses it and keeps nothing. */
    @Test
    fun nonsenseIsRefused() {
        assertContentEquals(REFUSED, card.answer(command(START, 0, byteArrayOf(0, 9))), "before SELECT")
        card.answer(SELECT)
        val bad = listOf(
            "", "80", "8001000000", "8001000003", "800100000200", "80010000020000" + "00", // no or wrong length
            "8001000002100100", // 4097 bytes
            "8002000000", "8003000000", "8007000000", "00b0000000",
        )
        for (c in bad) assertContentEquals(REFUSED, card.answer(bytes(c)), c)
        // More than was announced, out of order, or ended too soon.
        card.answer(command(START, 0, byteArrayOf(0, 3)))
        assertContentEquals(REFUSED, card.answer(command(SWAP, 1, ByteArray(3))))
        assertContentEquals(REFUSED, card.answer(command(SWAP, 0, ByteArray(4))))
        assertContentEquals(REFUSED, card.answer(command(END, 0, ByteArray(64))))
        assertEquals(0, got.size)
    }

    /** A reader also copes with a card that answers anything. */
    @Test
    fun aStrangeCardIsRefused() {
        for (length in listOf("0000", "1001", "ffff", "01", "")) {
            assertFailsWith<IOException>(length) {
                readerSwap(a) { c -> if (c.contentEquals(SELECT)) OK else bytes(length) + OK }
            }
        }
        assertFailsWith<IOException> { readerSwap(a) { ByteArray(0) } }
    }

    @Test
    fun theManifestRegistersTheSameName() {
        val name = AID.joinToString("") { "%02X".format(it) }
        assertTrue(File("src/main/res/xml/touch_card.xml").readText().contains("\"$name\""), name)
    }
}
