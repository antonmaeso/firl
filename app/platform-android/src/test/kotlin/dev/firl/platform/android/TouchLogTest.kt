package dev.firl.platform.android

import dev.firl.platform.TouchLog
import dev.firl.platform.TouchStep
import kotlin.test.assertEquals
import org.junit.jupiter.api.Test

/** The Bluetooth steps for the debug log (ADR 0081, ADR 0068 point 10). */
class TouchLogTest {
    /** 🔒 A step is a fixed name and a number: nothing about a person (a name, a tag, a payload) can get in. */
    @Test
    fun aStepTakesNoText() {
        val note = TouchLog::class.java.declaredMethods.single { it.name == "note" }
        assertEquals(listOf(TouchStep::class.java, java.lang.Long::class.java), note.parameterTypes.toList())
    }

    @Test
    fun noneNotesNothing() {
        TouchLog.NONE.note(TouchStep.LOSS, 46) // nothing to see, nothing thrown
    }
}
