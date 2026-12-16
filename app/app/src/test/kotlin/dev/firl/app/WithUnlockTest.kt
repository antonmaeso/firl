package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.platform.android.UnlockState
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import org.junit.jupiter.api.Test

/** Opening the phone after the unlock window waits for the unlock (Phase 3 run, 2026-12-15, finding 1). */
class WithUnlockTest {
    /** Stands in for FirlNode.open: fails as the signer does until the person unlocks. */
    private class Open(private val unlock: UnlockState) {
        var calls = 0
        var unlocked = false
        fun run(): String {
            calls++
            if (!unlocked) {
                unlock.ask()
                error("the device key didn't sign")
            }
            return "open"
        }
    }

    @Test
    fun waitsForTheUnlockThenOpens() = runBlocking {
        val unlock = UnlockState()
        val open = Open(unlock)
        val opening = async { withUnlock(unlock) { open.run() } }
        while (!unlock.needed.value) yield()
        open.unlocked = true
        unlock.unlocked()
        assertEquals("open", opening.await())
        assertEquals(2, open.calls)
    }

    @Test
    fun aDismissedPromptSaysToUnlockFirst() = runBlocking {
        val unlock = UnlockState()
        val open = Open(unlock)
        val opening = async { runCatching { withUnlock(unlock) { open.run() } } }
        while (!unlock.needed.value) yield()
        unlock.dismissed()
        val problem = opening.await().exceptionOrNull() as FirlProblem
        assertEquals(FirlProblem.Kind.CANNOT_START, problem.kind)
        assertEquals(UNLOCK_FIRST, problem.reason)
        assertEquals(1, open.calls)
    }

    @Test
    fun noAnswerInTimeSaysToUnlockFirst() = runBlocking {
        val unlock = UnlockState()
        val problem = assertFailsWith<FirlProblem> { withUnlock(unlock, waitMillis = 50) { Open(unlock).run() } }
        assertEquals(UNLOCK_FIRST, problem.reason)
    }

    @Test
    fun otherFailuresPassThroughWithoutWaiting() = runBlocking {
        val unlock = UnlockState()
        var calls = 0
        val e = assertFailsWith<IllegalStateException> {
            withUnlock(unlock) {
                calls++
                error("the relay is wrong")
            }
        }
        assertEquals("the relay is wrong", e.message)
        assertEquals(1, calls)
    }

    @Test
    fun givesUpAfterTheLastAttempt() = runBlocking {
        val unlock = UnlockState()
        var calls = 0
        val opening = async {
            runCatching {
                withUnlock(unlock, attempts = 2) {
                    calls++
                    unlock.ask()
                    error("the device key didn't sign")
                }
            }
        }
        while (!unlock.needed.value) yield()
        unlock.unlocked()
        val e = opening.await().exceptionOrNull()
        assertEquals("the device key didn't sign", e?.message)
        assertEquals(2, calls)
    }

    @Test
    fun startRightAfterADismissalAsksAgain() = runBlocking {
        var now = 0L
        val unlock = UnlockState(quietMillis = 60_000) { now }
        unlock.ask()
        unlock.dismissed()
        now = 5_000
        val open = Open(unlock)
        val opening = async { withUnlock(unlock) { open.run() } }
        while (!unlock.needed.value) yield()
        open.unlocked = true
        unlock.unlocked()
        assertEquals("open", opening.await())
    }
}
