package dev.firl.platform

import androidx.compose.runtime.Composable

/** Swaps a few hundred bytes with a phone held against this one (NFC, ADR 0037). */
interface PhoneTouch {
    /**
     * While the calling screen is shown, gives [mine] to a phone that touches
     * this one and [onTheirs] what it gave. Nothing is offered or accepted
     * otherwise.
     *
     * [mine] is asked at the start of every touch, on any thread; null
     * refuses the touch. The others are called on the main thread.
     */
    @Composable
    fun rememberTouch(
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState
}

/** Can this phone be touched now? */
enum class TouchState { READY, SWITCHED_OFF, MISSING }

/** Why a touch gave nothing. */
enum class TouchProblem {
    /** The phones were moved apart too soon, or the data was damaged. */
    BROKEN,

    /** The other phone isn't showing the same screen, or isn't firl. */
    NOT_READY,
}
