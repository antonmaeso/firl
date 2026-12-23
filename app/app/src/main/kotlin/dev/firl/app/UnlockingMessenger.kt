package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.domain.Meeting
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.platform.android.UnlockState

/** What Confirm shows when the person didn't unlock in time, or dismissed the prompt. */
internal const val UNLOCK_TO_CONFIRM = "unlock the phone, then confirm again"

/**
 * The phone's [Messenger], with the step the person takes that signs with
 * the identity key (Confirm) waiting for an unlock (ADR 0060, K134): when the key's
 * window has run out, the phone's prompt shows and the step goes on by
 * itself once they unlocked, instead of failing first.
 */
internal class UnlockingMessenger(
    private val inner: Messenger,
    private val unlock: UnlockState,
    private val waitMillis: Long = 120_000,
) : Messenger by inner {
    /** On the phone that confirmed first, the finished meeting shows up here (see [MeetingHandoff]). */
    override fun meeting(): Meeting? = inner.meeting().also(MeetingHandoff::seen)

    override suspend fun confirmMeeting(): Person? = withUnlock(
        unlock,
        attempts = 2,
        waitMillis = waitMillis,
        stillLocked = { FirlProblem(FirlProblem.Kind.MEETING_FAILED, UNLOCK_TO_CONFIRM) },
    ) { inner.confirmMeeting() }.also { person -> if (person != null) MeetingHandoff.met(person) }
}
