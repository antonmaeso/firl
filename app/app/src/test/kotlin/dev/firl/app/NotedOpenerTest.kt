package dev.firl.app

import dev.firl.domain.DebugLog
import dev.firl.domain.FirlProblem
import dev.firl.domain.PhoneOpener
import dev.firl.testing.FakeMessenger
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Test

/** Opening the phone is noted in the debug log (ADR 0081), without the problem's words. */
class NotedOpenerTest {
    @Test
    fun anOpenedPhoneIsNoted() = runBlocking {
        val log = DebugLog(null)
        val opener = NotedOpener(object : PhoneOpener {
            override val defaultRelay = "https://firl.example.org"
            override suspend fun open(relayUrl: String?) = FakeMessenger()
        }, log)
        assertEquals("https://firl.example.org", opener.defaultRelay)
        opener.open("https://firl.example.org")
        assertTrue(" PHONE_OPENED" in log.export())
        assertFalse("example.org" in log.export())
    }

    /** 🔒 The kind is kept, the reason (which can name a person or an address) isn't. */
    @Test
    fun aProblemIsNotedByItsKind() = runBlocking {
        val log = DebugLog(null)
        val opener = NotedOpener(object : PhoneOpener {
            override suspend fun open(relayUrl: String?) =
                throw FirlProblem(FirlProblem.Kind.CANNOT_START, "Alice's relay at 192.168.1.50 refused")
        }, log)
        assertFailsWith<FirlProblem> { opener.open(null) }
        val out = log.export()
        assertTrue(" PHONE_NOT_OPENED CANNOT_START dev.firl.domain.FirlProblem" in out, out)
        assertFalse("Alice" in out || "192.168" in out, out)
    }
}
