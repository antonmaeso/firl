package dev.firl.app

import dev.firl.domain.Meeting
import dev.firl.domain.MeetingState
import dev.firl.domain.Person

/**
 * Hands a met person to the one screen waiting for a friend (a words recovery's friend step, ADR 0069).
 * The meeting itself doesn't change. It is met when both confirmed: on the phone that confirms last
 * its Confirm says so ([met]); on the other, the meeting read again does ([seen]). Either runs the
 * waiting callback once, with the person's id, and clears it. Nothing waits by default, so an
 * ordinary meeting is unaffected.
 */
object MeetingHandoff {
    @Volatile
    var waiting: ((String) -> Unit)? = null
        private set

    /** A meeting that was already over when the wait began doesn't count. */
    private var ignored: Long? = null

    /** The next meeting that confirms hands its person to [onMet]. [current] is the one on the screen now. */
    @Synchronized
    fun expectFriend(current: Meeting? = null, onMet: (String) -> Unit) {
        ignored = current?.id
        waiting = onMet
    }

    /** Stops waiting, for example when the person leaves the friend step. */
    @Synchronized
    fun cancelExpected() {
        waiting = null
    }

    /** A meeting confirmed [person]: the waiting callback gets the id, once. */
    fun met(person: Person) = take()?.invoke(person.id)

    /** The meeting as the core has it now: once both confirmed it, the same as [met]. */
    fun seen(meeting: Meeting?) {
        if (meeting?.state == MeetingState.MET && meeting.id != ignored) met(meeting.person)
    }

    @Synchronized
    private fun take(): ((String) -> Unit)? = waiting.also { waiting = null }
}
