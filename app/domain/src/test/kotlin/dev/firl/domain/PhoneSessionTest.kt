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

    /** ADR 0065: the phone gets the owner's name and photo when it opens and when they change. */
    @Test
    fun thePhoneGetsTheOwnersNameAndPhoto() = runTest {
        val sent = mutableListOf<Pair<String?, Photo?>>()
        val fake = object : Messenger by unusedMessenger() {
            override fun setProfile(name: String?, photo: Photo?) {
                if (photo?.jpeg?.size == 9) throw FirlProblem(FirlProblem.Kind.NOT_ALLOWED, "too big")
                sent += name to photo
            }
        }
        var own = OwnProfile("Ana", Photo(byteArrayOf(1)))
        val session = PhoneSession({ own }, { fake })
        session.profileChanged() // not open yet: nothing to tell
        session.open(null)
        own = OwnProfile("Anna", null)
        session.profileChanged()
        own = OwnProfile("Anna", Photo(ByteArray(9)))
        session.profileChanged()
        assertEquals(
            listOf<Pair<String?, Photo?>>("Ana" to Photo(byteArrayOf(1)), "Anna" to null, "Anna" to null),
            sent,
            "a refused photo is left out, the name still goes",
        )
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
