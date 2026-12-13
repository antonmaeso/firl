package dev.firl.platform.android

import java.io.IOException
import java.security.MessageDigest

// Swapping data in one touch, without Android (spike S6, ADR 0037). NFC lets
// only the reader speak first, so each of its commands carries a piece of its
// data, and each answer a piece of the card's. Both ends compare hashes: a
// touch that ends well gave each phone exactly what the other sent.
//
// This only carries bytes. Who they're from, and whether they can be
// trusted, is for the core and the person holding the phone.

/** Data per command: a short APDU holds 255 bytes at most. */
internal const val PIECE = 240

/** Far more than a meeting code; a limit on what a stranger can make us keep. */
internal const val MAX_BYTES = 4096

/** The app's name on NFC: F0 (private), "FIRL", format 1. Also in `res/xml/touch_card.xml`. */
internal val AID = byteArrayOf(0xF0.toByte()) + "FIRL".toByteArray() + 1
internal val OK = byteArrayOf(0x90.toByte(), 0)
internal val REFUSED = byteArrayOf(0x69, 0x85.toByte())

internal const val START = 1
internal const val SWAP = 2
internal const val END = 3

/** The other side isn't firl, or isn't ready to meet. */
internal class NotReady : IOException("not ready")

private fun hash(b: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(b)
private fun two(n: Int) = byteArrayOf((n shr 8).toByte(), n.toByte())
private fun number(b: ByteArray) = b.fold(0) { n, x -> (n shl 8) or (x.toInt() and 0xff) }
private fun piece(all: ByteArray, i: Int) =
    all.copyOfRange((i * PIECE).coerceAtMost(all.size), ((i + 1) * PIECE).coerceAtMost(all.size))

internal val SELECT = byteArrayOf(0, 0xA4.toByte(), 4, 0, AID.size.toByte()) + AID + 0

internal fun command(what: Int, i: Int, data: ByteArray): ByteArray {
    val head = byteArrayOf(0x80.toByte(), what.toByte()) + two(i)
    return if (data.isEmpty()) head + 0 else head + data.size.toByte() + data + 0
}

/**
 * The reader's side: gives [mine] and returns theirs. [send] passes a command
 * to the card and returns its answer. Throws [IOException] if it didn't work.
 */
internal fun readerSwap(mine: ByteArray, send: (ByteArray) -> ByteArray): ByteArray {
    fun ask(command: ByteArray): ByteArray? {
        val answer = send(command)
        val ok = answer.size >= 2 && answer.copyOfRange(answer.size - 2, answer.size).contentEquals(OK)
        return if (ok) answer.copyOf(answer.size - 2) else null
    }
    ask(SELECT) ?: throw NotReady()
    val length = number(ask(command(START, 0, two(mine.size))) ?: throw NotReady())
    if (length !in 1..MAX_BYTES) throw IOException("length")
    var theirs = ByteArray(0)
    var i = 0
    while (i * PIECE < maxOf(mine.size, length)) {
        theirs += ask(command(SWAP, i, piece(mine, i))) ?: throw IOException("swap")
        i++
    }
    val proof = ask(command(END, 0, hash(mine) + hash(theirs)))
    if (theirs.size != length || proof == null || !proof.contentEquals(hash(theirs))) throw IOException("damaged")
    return theirs
}

/** The card's side: answers one command at a time. [mine] is asked at every start. */
internal class CardSwap(private val mine: () -> ByteArray?, private val onTheirs: (ByteArray) -> Unit) {
    private var selected = false
    private var giving: ByteArray? = null
    private var length = 0
    private var theirs = ByteArray(0)
    private var next = 0

    /** A swap has begun and hasn't ended. */
    val underWay get() = giving != null

    /** The other phone left. */
    fun left() {
        selected = false
        giving = null
    }

    fun answer(c: ByteArray): ByteArray {
        if (c.contentEquals(SELECT)) {
            left()
            selected = true
            return OK
        }
        if (!selected || c.size < 5 || c[0] != 0x80.toByte()) return REFUSED
        val i = number(c.copyOfRange(2, 4))
        val n = c[4].toInt() and 0xff
        if (n > 0 && c.size != n + 6) return REFUSED
        val data = if (n == 0) ByteArray(0) else c.copyOfRange(5, 5 + n)
        return when (c[1].toInt()) {
            START -> {
                val l = if (data.size == 2) number(data) else 0
                if (l !in 1..MAX_BYTES) return REFUSED
                val give = mine()?.takeIf { it.size in 1..MAX_BYTES } ?: return REFUSED
                giving = give
                length = l
                theirs = ByteArray(0)
                next = 0
                two(give.size) + OK
            }
            SWAP -> {
                val give = giving
                if (give == null || i != next || theirs.size + data.size > length) return REFUSED
                next++
                theirs += data
                piece(give, i) + OK
            }
            END -> {
                val give = giving
                if (give == null || theirs.size != length || !data.contentEquals(hash(theirs) + hash(give))) return REFUSED
                left()
                onTheirs(theirs)
                hash(give) + OK
            }
            else -> REFUSED
        }
    }
}
