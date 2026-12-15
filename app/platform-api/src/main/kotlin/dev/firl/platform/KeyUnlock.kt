package dev.firl.platform

import kotlinx.coroutines.flow.StateFlow

/**
 * The identity key works for a few minutes after the person unlocks
 * (ADR 0060). When it asked for an unlock and didn't get one, [needed] is
 * true until they do; the app then shows the phone's unlock prompt.
 */
interface KeyUnlock {
    /** True while a signature waits for the person to unlock. */
    val needed: StateFlow<Boolean>

    /** The person unlocked (the prompt succeeded): signing works again. */
    fun unlocked()
}
