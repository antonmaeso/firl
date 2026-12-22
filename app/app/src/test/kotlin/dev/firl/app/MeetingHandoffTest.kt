package dev.firl.app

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
    fun withNothingWaitingAMeetingIsUnaffected() {
        MeetingHandoff.cancelExpected()
        MeetingHandoff.met(Person("p3", "Cy", false))
        assertNull(MeetingHandoff.waiting)
    }
}
