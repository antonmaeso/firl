package dev.firl.domain

import java.io.File
import java.nio.file.Files
import java.time.Instant
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

/** The debug log the person can share (ADR 0081). */
class DebugLogTest {
    private val at = Instant.parse("2026-12-16T22:30:00Z")
    private fun folder(): File = Files.createTempDirectory("debuglog").toFile()

    /** 🔒 Nothing that notes an entry takes text: no message, name or address can get in. */
    @Test
    fun notingTakesNoText() {
        val notes = DebugLog::class.java.declaredMethods.filter { it.name.startsWith("note") }
        assertTrue(notes.isNotEmpty())
        for (m in notes) {
            val text = m.parameterTypes.filter { CharSequence::class.java.isAssignableFrom(it) || it == ByteArray::class.java || it == CharArray::class.java || Collection::class.java.isAssignableFrom(it) }
            assertEquals(emptyList(), text, "${m.name} takes text")
        }
        val note = notes.single { it.name == "note" }
        assertEquals(
            listOf(DebugEvent::class.java, java.lang.Long::class.java, Enum::class.java, Throwable::class.java),
            note.parameterTypes.toList(),
        )
    }

    /** 🔒 An error keeps its types and code locations, never its message (which can quote anything). */
    @Test
    fun anErrorLosesItsMessage() {
        val secret = "zebrafish42 from Alice at 192.168.1.23"
        val error = IllegalStateException(secret, FirlProblem(FirlProblem.Kind.OUT_OF_REACH, secret))
        val log = DebugLog(null, now = { at })
        log.note(DebugEvent.CRASH, error = error)
        val out = log.export()
        assertFalse("zebrafish42" in out || "Alice" in out || "192.168" in out, out)
        assertTrue("CRASH java.lang.IllegalStateException at dev.firl.domain.DebugLogTest.anErrorLosesItsMessage" in out, out)
        assertTrue("caused by dev.firl.domain.FirlProblem" in out, out)
    }

    private enum class Step { LOSS, SWAPPED }

    /** A Bluetooth step (ADR 0068): its fixed name and a number, as the app writes it. */
    @Test
    fun aBluetoothStepIsANameAndANumber() {
        val log = DebugLog(null, now = { at })
        log.note(DebugEvent.BLUETOOTH, count = 46, detail = Step.LOSS)
        log.note(DebugEvent.BLUETOOTH, detail = Step.SWAPPED)
        val out = log.export()
        assertTrue("2026-12-16 22:30:00Z BLUETOOTH 46 LOSS\n" in out, out)
        assertTrue("2026-12-16 22:30:00Z BLUETOOTH SWAPPED\n" in out, out)
    }

    @Test
    fun entriesAreTimedAndShared() {
        val log = DebugLog(null, about = "firl 0.1.0 (3) · Android 15 · Pixel 8", now = { at })
        log.note(DebugEvent.APP_STARTED, count = 3)
        log.note(DebugEvent.PHONE_NOT_OPENED, detail = FirlProblem.Kind.CANNOT_START)
        assertEquals(
            """
            firl debug log (no messages, names or contacts)
            firl 0.1.0 (3) · Android 15 · Pixel 8
            exported 2026-12-16 22:30:00Z
            2026-12-16 22:30:00Z APP_STARTED 3
            2026-12-16 22:30:00Z PHONE_NOT_OPENED CANNOT_START

            """.trimIndent(),
            log.export(),
        )
    }

    @Test
    fun itOutlivesTheProcessAndStaysSmall() {
        val file = File(folder(), "debug.log")
        val first = DebugLog(file, now = { at })
        repeat(DebugLog.MAX_LINES + 10) { first.note(DebugEvent.CATCH_UP_DONE, count = it.toLong()) }
        val again = DebugLog(file, now = { at })
        val lines = again.export().lines().filter { "CATCH_UP_DONE" in it }
        assertEquals(DebugLog.MAX_LINES, lines.size)
        assertTrue(lines.first().endsWith(" 10"), lines.first())
        assertTrue(lines.last().endsWith(" ${DebugLog.MAX_LINES + 9}"), lines.last())
        again.clear()
        assertFalse("CATCH_UP_DONE" in DebugLog(file, now = { at }).export())
    }

    @Test
    fun anUnreadableFileStartsEmpty() {
        val dir = folder()
        val notAFile = File(dir, "debug.log").also { it.mkdir() }
        val log = DebugLog(notAFile, now = { at })
        log.note(DebugEvent.APP_STARTED)
        assertTrue("APP_STARTED" in log.export())
    }
}
