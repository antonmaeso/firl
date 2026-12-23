package dev.firl.app

import dev.firl.domain.Meeting
import dev.firl.domain.MeetingState
import dev.firl.domain.Person
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class MeetingHandoffTest {
    @Test
    fun aConfirmedMeetingHandsItsPersonToTheWaitingFriendStepOnce() {
        val got = mutableListOf<String>()
        MeetingHandoff.expectFriend { got += it }
        MeetingHandoff.met(Person("p1", "Ana", false))
        MeetingHandoff.met(Person("p2", "Bo", false))
        assertEquals(listOf("p1"), got)
    }

    @Test
    fun thePhoneThatConfirmedFirstHandsOverWhenItSeesTheMeetingDone() {
        val got = mutableListOf<String>()
        fun meeting(id: Long, who: String, state: MeetingState) = Meeting(id, Person(who, who, false), emptyList(), state)
        // The last friend's meeting is still the core's when the wait for the next one begins.
        val last = meeting(1, "ana", MeetingState.MET)
        MeetingHandoff.expectFriend(last) { got += it }
        MeetingHandoff.seen(last)
        MeetingHandoff.seen(meeting(2, "bo", MeetingState.WAITING_FOR_THEM))
        assertEquals(emptyList(), got)
        MeetingHandoff.seen(meeting(2, "bo", MeetingState.MET))
        MeetingHandoff.seen(meeting(2, "bo", MeetingState.MET))
        assertEquals(listOf("bo"), got)
    }

    @Test
    fun withNothingWaitingAMeetingIsUnaffected() {
        MeetingHandoff.cancelExpected()
        MeetingHandoff.met(Person("p3", "Cy", false))
        assertNull(MeetingHandoff.waiting)
    }
}
