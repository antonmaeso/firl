package dev.firl.app

import dev.firl.domain.FirlProblem
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The release variant's choices (ADR 0070). */
class HardwareVariantTest {
    /** 🔒 No screenshots of a release build. */
    @Test
    fun screensAreSecure() = assertTrue(SECURE_SCREENS)

    /** 🔒 No test relay (dev only, ADR 0040): the person types theirs. */
    @Test
    fun thereIsNoDefaultRelay() = assertNull(HardwarePhoneOpener().defaultRelay)

    /** Until hardware keys exist (K150) it can't open a phone, and says so. */
    @Test
    fun itCantOpenAPhoneYet() {
        val e = assertFailsWith<FirlProblem> { runBlocking { HardwarePhoneOpener().open("https://relay.example") } }
        assertEquals(FirlProblem.Kind.CANNOT_START, e.kind)
    }
}
