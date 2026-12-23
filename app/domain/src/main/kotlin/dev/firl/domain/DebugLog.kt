package dev.firl.domain

import java.io.File
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter

/**
 * What the debug log can say happened (ADR 0081). Fixed words only: an entry
 * never holds text from a person, a message, a name, a contact or an address.
 */
enum class DebugEvent {
    /** The app process started; the number is the build's version code. */
    APP_STARTED,

    /** The phone's data was opened. */
    PHONE_OPENED,

    /** The phone's data couldn't be opened; the detail is the problem's kind. */
    PHONE_NOT_OPENED,

    /** A background catch-up finished (ADR 0041). */
    CATCH_UP_DONE,

    /** A background catch-up ran out of time. */
    CATCH_UP_TIMED_OUT,

    /** A background catch-up failed; the detail is the problem's kind, if known. */
    CATCH_UP_FAILED,

    /** The person chose another relay. */
    RELAY_CHANGED,

    /** The app crashed; the error's type and where it happened follow. */
    CRASH,

    /**
     * A step of meeting over Bluetooth (ADR 0068); the detail is the step's
     * fixed name, the number its value (dB of path loss, Android's status
     * code, chunks or bytes), never anything about a person.
     */
    BLUETOOTH,

    /** A step of looking for a contact who moved to a new phone (ADR 0069): a [LookStep] and its number, never about whom. */
    LOOK,

    /** A touch's handshake failed; the detail is the problem's kind, the error's types follow. */
    TOUCH_FAILED,
}

/** The steps of [DebugEvent.LOOK], as the core gives them (`LookStep` in `firl-ffi`). */
enum class LookStep {
    /** There is no directory to look in. */
    NO_DIRECTORY,

    /** No contact's recovery cert is known, so none can be looked for. */
    NOBODY_TO_LOOK_FOR,

    /** The next look is due in this many hours. */
    NEXT_LOOK,

    /** Looking for this many contacts now. */
    LOOKING,

    /** This many of a contact's slots couldn't be looked up. */
    UNANSWERED,

    /** No move was in the slots; they held this many values. */
    NO_MOVE,

    /** This many moves were found. */
    MOVE_FOUND,

    /** A words move was seen for the first time: its 48 hours start. */
    FIRST_SEEN,

    /** The move counts in this many hours. */
    WAITING,

    /** The old phone cancelled the move. */
    CANCELLED,

    /** The move doesn't check out. */
    NOT_COUNTED,

    /** The new phone's own card wasn't found; its slot held this many values. */
    NO_CARD,

    /** The new phone didn't answer. */
    NO_ANSWER,

    /** The new phone refused, or its answer didn't check out. */
    REFUSED,

    /** The new phone took the old one's place here. */
    FOLLOWED,
}

/**
 * A small log of what happened, kept on the phone only, for the person to
 * share when something goes wrong (ADR 0081). It replaces logcat, which firl
 * doesn't use (K60, ADR 0070): nothing is written anywhere else.
 *
 * 🔒 It can't hold content: [note] takes no text at all, only an [DebugEvent],
 * a number, an enum (whose name is fixed in the code) and an error, of which
 * only the type names and code locations are kept, never the message (an
 * error's message can quote anything). [about] is the build and phone model,
 * from the app's code.
 *
 * The newest [MAX_LINES] lines are kept in [file] (in the app's private
 * folder); null keeps them in memory only. Safe to call from any thread.
 */
class DebugLog(
    private val file: File?,
    private val about: String = "",
    private val now: () -> Instant = Instant::now,
) {
    private val lines = ArrayDeque<String>()

    init {
        val old = try {
            file?.takeIf { it.isFile }?.readLines().orEmpty()
        } catch (_: Exception) {
            emptyList()
        }
        lines.addAll(old.takeLast(MAX_LINES))
    }

    /** Notes that [event] happened, with a [count], a [detail] and an [error] if there are any. */
    fun note(event: DebugEvent, count: Long? = null, detail: Enum<*>? = null, error: Throwable? = null) {
        val line = buildString {
            append(STAMP.format(now())).append(' ').append(event.name)
            if (count != null) append(' ').append(count)
            if (detail != null) append(' ').append(detail.name)
            if (error != null) append(' ').append(whereFrom(error))
        }
        synchronized(lines) {
            lines.addLast(line)
            while (lines.size > MAX_LINES) lines.removeFirst()
            save()
        }
    }

    /** The whole log, as the person shares it. */
    fun export(): String = synchronized(lines) {
        buildString {
            append("firl debug log (no messages, names or contacts)\n")
            if (about.isNotEmpty()) append(about).append('\n')
            append("exported ").append(STAMP.format(now())).append('\n')
            lines.forEach { append(it).append('\n') }
        }
    }

    /** Forgets everything. */
    fun clear() = synchronized(lines) {
        lines.clear()
        save()
    }

    private fun save() {
        val f = file ?: return
        try {
            val temp = File(f.path + ".new")
            temp.writeText(lines.joinToString("\n", postfix = if (lines.isEmpty()) "" else "\n"))
            if (!temp.renameTo(f)) {
                f.delete()
                temp.renameTo(f)
            }
        } catch (_: Exception) {
            // A full disk loses log lines, nothing else.
        }
    }

    companion object {
        /** About two weeks of ordinary use (a catch-up every 15 minutes). */
        const val MAX_LINES = 1500

        /** Code locations kept per error. */
        const val FRAMES = 12

        private val STAMP = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss'Z'").withZone(ZoneOffset.UTC)

        /**
         * 🔒 An error as its type names and code locations, without any
         * message: `IllegalStateException at a.B.c(B.kt:12) < … caused by …`.
         */
        fun whereFrom(error: Throwable): String = buildString {
            var e: Throwable? = error
            var depth = 0
            while (e != null && depth < 4) {
                if (depth > 0) append(" caused by ")
                append(e.javaClass.name)
                e.stackTrace.take(FRAMES).forEachIndexed { i, f ->
                    append(if (i == 0) " at " else " < ")
                    append(f.className).append('.').append(f.methodName)
                    if (f.lineNumber > 0) append(':').append(f.lineNumber)
                }
                e = e.cause?.takeIf { it !== e }
                depth++
            }
        }
    }
}
