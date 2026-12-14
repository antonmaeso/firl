package dev.firl.domain

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertSame
import kotlinx.coroutines.test.runTest

class PhoneSessionTest {
    @Test
    fun thePhoneIsOpenedOnce() = runTest {
        var opened = 0
        val relays = mutableListOf<String?>()
        val fake = object : Messenger by unusedMessenger() {}
        val session = PhoneSession { relay -> opened++; relays += relay; fake }
        assertFailsWith<IllegalStateException> { session.require() }
        assertSame(fake, session.open("http://pi:3340"))
        assertSame(fake, session.open("http://other:3340"))
        assertEquals(1, opened)
        assertEquals(listOf<String?>("http://pi:3340"), relays)
        assertSame(fake, session.require())
    }

    @Test
    fun problemsReadWell() {
        assertEquals("Catching up, try again in a moment", FirlProblem(FirlProblem.Kind.CATCHING_UP, "x").forPeople())
        assertEquals("Bo's phone can't be reached right now. Try again when it's online", FirlProblem(FirlProblem.Kind.OUT_OF_REACH, "Bo").forPeople())
        assertEquals("Not allowed: they haven't met", FirlProblem(FirlProblem.Kind.NOT_ALLOWED, "they haven't met").forPeople())
    }
}

private fun unusedMessenger(): Messenger = java.lang.reflect.Proxy.newProxyInstance(
    Messenger::class.java.classLoader,
    arrayOf(Messenger::class.java),
) { _, _, _ -> error("not used") } as Messenger
