package dev.firl.app

import dev.firl.domain.Person

/**
 * Hands a met person to the one screen waiting for a friend (a words recovery's friend step, ADR 0069).
 * The meeting itself doesn't change: when its Confirm succeeds, [met] runs the waiting callback once,
 * with the person's id, and clears it. Nothing waits by default, so an ordinary meeting is unaffected.
 */
object MeetingHandoff {
    @Volatile
    var waiting: ((String) -> Unit)? = null
        private set

    /** The next meeting that confirms hands its person to [onMet]. */
    fun expectFriend(onMet: (String) -> Unit) {
        waiting = onMet
    }

    /** Stops waiting, for example when the person leaves the friend step. */
    fun cancelExpected() {
        waiting = null
    }

    /** A meeting confirmed [person]: the waiting callback gets the id, once. */
    fun met(person: Person) {
        val onMet = waiting ?: return
        waiting = null
        onMet(person.id)
    }
}
