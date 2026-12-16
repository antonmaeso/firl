package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.platform.android.UnlockState

/** What Confirm shows when the person didn't unlock in time, or dismissed the prompt. */
internal const val UNLOCK_TO_CONFIRM = "unlock the phone, then confirm again"

/**
 * The phone's [Messenger], with the steps the person takes that sign with
 * the identity key waiting for an unlock (ADR 0060, K134): when the key's
 * window has run out, the phone's prompt shows and the step goes on by
 * itself once they unlocked, instead of failing first.
 */
internal class UnlockingMessenger(
    private val inner: Messenger,
    private val unlock: UnlockState,
    private val waitMillis: Long = 120_000,
) : Messenger by inner {
    override suspend fun confirmMeeting(): Person? = withUnlock(
        unlock,
        attempts = 2,
        waitMillis = waitMillis,
        stillLocked = { FirlProblem(FirlProblem.Kind.MEETING_FAILED, UNLOCK_TO_CONFIRM) },
    ) { inner.confirmMeeting() }
}
