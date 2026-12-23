package dev.firl.domain

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.RecoveryAnswer
import uniffi.firl_ffi.SavedRecoveryProblem
import uniffi.firl_ffi.WordsRecoveryState
import uniffi.firl_ffi.WordsRecoveryStatus
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

/** The new phone's meeting with a friend, as calls to the core (ADR 0069). */
@OptIn(ExperimentalCoroutinesApi::class)
class FirlWordsRecoveryTest {
    /** A core whose friend unlocks after [unlocksAfter] asks. */
    private class NewPhone(var unlocksAfter: Int, val needed: Int = 2) : FakeNode() {
        val steps = mutableListOf<String>()
        var found = 0
        var state = WordsRecoveryState.COLLECTING
        var refusedHolds = 0
        var saved = false
        var savedProblem: SavedRecoveryProblem? = null

        override suspend fun recoveryHoldInMeeting() {
            steps += "hold"
            if (refusedHolds > 0) {
                refusedHolds--
                throw FirlException.RecoveryFailed("the friend holds nothing for that owner")
            }
        }

        override suspend fun recoveryAskInMeeting(): RecoveryAnswer {
            steps += "ask"
            if (--unlocksAfter > 0) return RecoveryAnswer.Waiting
            found++
            if (found == needed) state = WordsRecoveryState.READY
            return RecoveryAnswer.Found(found.toUInt())
        }

        override fun wordsMeetingEnd() {
            steps += "end"
        }

        override fun saveWordsRecovery() {
            steps += "save"
        }

        override suspend fun finishWordsRecovery() {
            steps += "finish"
            state = WordsRecoveryState.FINISHED
        }

        override fun resumeWordsRecovery() {
            if (!saved) throw FirlException.RecoveryFailed("no saved recovery")
            if (savedProblem == null) state = WordsRecoveryState.COLLECTING
        }

        override fun wordsRecoveryStatus() = WordsRecoveryStatus(
            state = state,
            found = found.toUInt(),
            needed = if (found == 0) 0u else needed.toUInt(),
            waitEndsAt = if (state == WordsRecoveryState.FINISHED) 1_800_172_800uL else null,
            savedProblem = savedProblem,
        )
    }

    /** A phone in use can't start a recovery, and isn't told that its words are wrong. */
    @Test
    fun aPhoneInUseIsToldWhyItCantRecover() = runTest {
        val node = object : FakeNode() {
            override fun startWordsRecovery(words: List<String>) = throw FirlException.RecoveryFailed(
                "this phone already has contacts, chats or groups: a recovery starts on a new phone or after an app reset",
            )
        }
        val refused = assertFailsWith<FirlProblem> { FirlWordsRecovery(node).enterRecoveryWords(List(6) { "zoo" }) }
        assertTrue(refused.forPeople().startsWith("This phone already has people or chats."), refused.forPeople())
    }

    @Test
    fun aFriendIsAskedUntilTheyUnlockAndThenTheMeetingEnds() = runTest {
        val node = NewPhone(unlocksAfter = 3)
        FirlWordsRecovery(node, clock = { currentTime / 1000 }).meetFriend()
        assertEquals(listOf("hold", "ask", "ask", "ask", "end", "save"), node.steps)
    }

    @Test
    fun theLastFriendStartsThe48Hours() = runTest {
        val node = NewPhone(unlocksAfter = 1, needed = 1)
        val port = FirlWordsRecovery(node, clock = { currentTime / 1000 })
        port.meetFriend()
        assertEquals(listOf("hold", "ask", "end", "finish"), node.steps)
        assertEquals(1_800_172_800L, port.waitEndsAt())
    }

    @Test
    fun aFriendWhoIsAMomentLateIsAskedAgainForTheHold() = runTest {
        val node = NewPhone(unlocksAfter = 1).apply { refusedHolds = 2 }
        FirlWordsRecovery(node, clock = { currentTime / 1000 }).meetFriend()
        assertEquals(listOf("hold", "hold", "hold", "ask", "end", "save"), node.steps)
    }

    @Test
    fun aFriendWhoNeverUnlocksIsAProblemAndLeavesTheMeetingOpen() = runTest {
        val node = NewPhone(unlocksAfter = Int.MAX_VALUE)
        val e = assertThrows<WordsRecoveryProblem> {
            kotlinx.coroutines.runBlocking {
                var secs = 0L
                FirlWordsRecovery(node, clock = { secs += 200; secs }).meetFriend()
            }
        }
        assertEquals(RecoveryProblem.FRIEND_DID_NOT_ANSWER, e.problem)
        assertFalse("end" in node.steps)
    }

    @Test
    fun recoveryModeIsOnBeforeAnyFriendHasSaidHowManyAreNeeded() {
        val port = FirlWordsRecovery(NewPhone(unlocksAfter = 1))
        assertTrue(port.inRecoveryMode())
        assertFalse(port.meetings().allMet, "0 of 0 isn't done")
    }

    @Test
    fun aSavedRecoveryIsResumedAndNoneMeansTypeTheWords() = runTest {
        val node = NewPhone(unlocksAfter = 1).apply { state = WordsRecoveryState.NOT_STARTED }
        val port = FirlWordsRecovery(node, clock = { currentTime / 1000 })
        assertFalse(port.resumeRecovery())
        node.saved = true
        assertTrue(port.resumeRecovery())
    }

    /** Not "nothing saved": the friends met before would be lost without a word. */
    @Test
    fun aSavedRecoveryThatCantGoOnSaysWhy() {
        val why = mapOf(
            SavedRecoveryProblem.OLDER_VERSION to RecoveryProblem.SAVED_IN_OLDER_VERSION,
            SavedRecoveryProblem.DAMAGED to RecoveryProblem.SAVED_IS_DAMAGED,
        )
        for ((core, shown) in why) {
            val node = NewPhone(unlocksAfter = 1).apply {
                state = WordsRecoveryState.NOT_STARTED
                saved = true
                savedProblem = core
            }
            val e = assertThrows<WordsRecoveryProblem> {
                kotlinx.coroutines.runBlocking { FirlWordsRecovery(node).resumeRecovery() }
            }
            assertEquals(shown, e.problem)
        }
    }
}
