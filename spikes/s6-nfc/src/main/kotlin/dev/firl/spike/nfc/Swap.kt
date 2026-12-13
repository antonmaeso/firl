package dev.firl.spike.nfc

import java.io.IOException
import java.security.MessageDigest
import java.security.SecureRandom

// The swap, without Android: one phone reads, the other answers as a card.
// NFC lets only the reader speak first, so every command carries a piece of
// the reader's data, and its answer a piece of the card's.

/** How much each phone sends, one after the other in the same touch. */
val STEPS = listOf(400, 4096)

/** Data per command: short APDUs hold 255 bytes at most. */
const val PIECE = 240
const val MAX_LENGTH = 65_536

val AID = byteArrayOf(0xF0.toByte()) + "FIRLS6".toByteArray()
val OK = byteArrayOf(0x90.toByte(), 0)
val NO = byteArrayOf(0x69, 0x85.toByte())

const val START = 1
const val SWAP = 2
const val END = 3
const val BYE = 4

/** The card's part went wrong, or it isn't this app. */
class Refused(why: String) : IOException(why)

fun random(n: Int) = ByteArray(n).also { SecureRandom().nextBytes(it) }
fun sha(b: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(b)
fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }
private fun int4(n: Int) = byteArrayOf((n shr 24).toByte(), (n shr 16).toByte(), (n shr 8).toByte(), n.toByte())
private fun toInt(b: ByteArray) = b.fold(0) { n, x -> (n shl 8) or (x.toInt() and 0xff) }
private fun piece(all: ByteArray, i: Int) =
    all.copyOfRange((i * PIECE).coerceAtMost(all.size), ((i + 1) * PIECE).coerceAtMost(all.size))

private fun command(what: Int, a: Int, data: ByteArray): ByteArray {
    val head = byteArrayOf(0x80.toByte(), what.toByte(), (a shr 8).toByte(), a.toByte())
    return if (data.isEmpty()) head + 0 else head + data.size.toByte() + data + 0
}

fun select() = byteArrayOf(0, 0xA4.toByte(), 4, 0, AID.size.toByte()) + AID + 0

/** The reader's side. [send] gives the card a command and returns its answer. */
fun read(send: (ByteArray) -> ByteArray, sid: ByteArray, clock: () -> Long, stepTook: (Long) -> Unit) {
    fun ask(command: ByteArray): ByteArray {
        val answer = send(command)
        if (answer.size < 2 || !answer.takeLast(2).toByteArray().contentEquals(OK)) throw Refused("refused ${hex(answer.take(8).toByteArray())}")
        return answer.copyOf(answer.size - 2)
    }
    ask(select())
    STEPS.forEachIndexed { step, size ->
        val began = clock()
        val mine = random(size)
        val length = toInt(ask(command(START, step, sid + int4(size))))
        if (length !in 1..MAX_LENGTH) throw Refused("length $length")
        var theirs = ByteArray(0)
        var i = 0
        while (i * PIECE < maxOf(size, length)) {
            theirs += ask(command(SWAP, i, piece(mine, i)))
            i++
        }
        if (!ask(command(END, step, sha(theirs) + sha(mine))).contentEquals(sha(theirs)) || theirs.size != length) {
            throw Refused("changed on the way")
        }
        stepTook(clock() - began)
    }
    ask(command(BYE, 0, ByteArray(0)))
}

/** The card's side: answers one command at a time. A new SELECT starts over. */
class Card(private val clock: () -> Long) {
    var sid = ""
        private set
    val took = mutableListOf<Long>()
    var done = false
        private set
    private var open = false
    private var step = -1
    private var began = 0L
    private var mine = ByteArray(0)
    private var length = 0
    private var theirs = ByteArray(0)
    private var next = 0

    fun answer(c: ByteArray): ByteArray {
        if (c.contentEquals(select())) {
            open = true; done = false; step = -1; sid = ""; took.clear()
            return OK
        }
        if (!open || c.size < 5 || c[0] != 0x80.toByte()) return NO
        val a = toInt(c.copyOfRange(2, 4))
        val n = c[4].toInt() and 0xff
        if (n > 0 && c.size != n + 6) return NO
        val data = if (n == 0) ByteArray(0) else c.copyOfRange(5, 5 + n)
        return when (c[1].toInt()) {
            START -> {
                val l = if (data.size == 12) toInt(data.copyOfRange(8, 12)) else 0
                if (a != step + 1 || a >= STEPS.size || l !in 1..MAX_LENGTH) return NO
                step = a; sid = hex(data.copyOf(8)); length = l; began = clock()
                theirs = ByteArray(0); next = 0; mine = random(STEPS[a])
                int4(mine.size) + OK
            }
            SWAP -> {
                if (step < 0 || a != next || theirs.size + data.size > length) return NO
                next++
                theirs += data
                piece(mine, a) + OK
            }
            END -> {
                if (a != step || theirs.size != length || !data.contentEquals(sha(mine) + sha(theirs))) return NO
                took += clock() - began
                sha(mine) + OK
            }
            BYE -> if (took.size == STEPS.size) { done = true; open = false; OK } else NO
            else -> NO
        }
    }
}
