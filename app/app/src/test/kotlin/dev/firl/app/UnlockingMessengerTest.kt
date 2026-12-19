package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.platform.android.UnlockState
import dev.firl.testing.FakeMessenger
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import kotlin.test.assertEquals
import org.junit.jupiter.api.Test

/** K134: Confirm waits for the unlock and goes on by itself, instead of failing first. */
class UnlockingMessengerTest {
    private val ana = Person("bb", "Ana", false)

    /** Refuses to confirm, as the locked key does, until the person unlocks. */
    private class LockedPhone(private val unlock: UnlockState, private val ana: Person) : Messenger by FakeMessenger() {
        var unlocked = false
        var confirms = 0
        override suspend fun confirmMeeting(): Person? {
            confirms++
            if (!unlocked) {
                unlock.ask()
                throw FirlProblem(FirlProblem.Kind.MEETING_FAILED, "unlock the phone, then confirm again")
            }
            return ana
        }
    }

    @Test
    fun confirmWaitsForTheUnlockThenGoesOn() = runBlocking {
        val unlock = UnlockState()
        val phone = LockedPhone(unlock, ana)
        val confirming = async { UnlockingMessenger(phone, unlock).confirmMeeting() }
        while (!unlock.needed.value) yield()
        phone.unlocked = true
        unlock.unlocked()
        assertEquals(ana, confirming.await())
        assertEquals(2, phone.confirms)
    }

    @Test
    fun aDismissedPromptSaysToUnlockAndConfirmAgain() = runBlocking {
        val unlock = UnlockState()
        val phone = LockedPhone(unlock, ana)
        val confirming = async { runCatching { UnlockingMessenger(phone, unlock).confirmMeeting() } }
        while (!unlock.needed.value) yield()
        unlock.dismissed()
        val problem = confirming.await().exceptionOrNull() as FirlProblem
        assertEquals(FirlProblem.Kind.MEETING_FAILED, problem.kind)
        assertEquals(UNLOCK_TO_CONFIRM, problem.reason)
        assertEquals(1, phone.confirms)
    }

    @Test
    fun anUnlockedKeyConfirmsAtOnce() = runBlocking {
        val unlock = UnlockState()
        val phone = LockedPhone(unlock, ana).apply { unlocked = true }
        assertEquals(ana, UnlockingMessenger(phone, unlock).confirmMeeting())
        assertEquals(1, phone.confirms)
    }

    /** Vouching signs with the identity key too (ADR 0063): it waits for the unlock the same way. */
    @Test
    fun vouchingWaitsForTheUnlockThenGoesOn() = runBlocking {
        val unlock = UnlockState()
        var unlocked = false
        var tries = 0
        val phone = object : Messenger by FakeMessenger() {
            override suspend fun vouchFor(newId: String, lostId: String) {
                tries++
                if (!unlocked) {
                    unlock.ask()
                    throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "the device key didn't sign")
                }
            }
        }
        val vouching = async { UnlockingMessenger(phone, unlock).vouchFor("n", "k") }
        while (!unlock.needed.value) yield()
        unlocked = true
        unlock.unlocked()
        vouching.await()
        assertEquals(2, tries)
    }
}
