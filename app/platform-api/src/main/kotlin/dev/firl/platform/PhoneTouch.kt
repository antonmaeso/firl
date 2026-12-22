package dev.firl.platform

import androidx.compose.runtime.Composable

/** Swaps a few hundred bytes with a phone held against this one (Bluetooth, [NearbyTouch]; or NFC, ADR 0037, in dev builds). */
interface PhoneTouch {
    /** Whether the touch goes over Bluetooth (always in release builds), so the screen can say so (ADR 0068). */
    val byBluetooth: Boolean get() = false

    /** Whether the person can choose between NFC and Bluetooth: a dev build on a phone with both (ADR 0068 point 13). */
    val canChoose: Boolean get() = false

    /**
     * Meet over Bluetooth ([bluetooth]) or NFC from now on, when [canChoose];
     * kept across restarts. The other one stops listening first: never both.
     */
    fun choose(bluetooth: Boolean) = Unit

    /**
     * While the calling screen is shown, gives [mine] to a phone that touches
     * this one and [onTheirs] what it gave. Nothing is offered or accepted
     * otherwise.
     *
     * [mine] is asked at the start of every touch, on any thread; null
     * refuses the touch. The others are called on the main thread.
     *
     * A new [attempt] starts listening again from scratch, as if the screen
     * had just opened: a touch that was half done is dropped.
     */
    @Composable
    fun rememberTouch(
        attempt: Int,
        mine: () -> ByteArray?,
        onTheirs: (ByteArray) -> Unit,
        onProblem: (TouchProblem) -> Unit,
    ): TouchState
}

/**
 * The same swap over Bluetooth LE, with phones held together (ADR 0068): on
 * every phone, and later iPhones. Only phones that are close are
 * met, but Bluetooth can't prove who is at the other end: the emoji can.
 */
interface NearbyTouch : PhoneTouch {
    override val byBluetooth: Boolean get() = true
}

/** Can this phone be touched now? */
enum class TouchState {
    READY,
    SWITCHED_OFF,
    MISSING,

    /** The person hasn't allowed it yet (Bluetooth permissions): a new attempt asks again. */
    NEEDS_PERMISSION,
}

/** Why a touch gave nothing. */
enum class TouchProblem {
    /** The phones were moved apart too soon, or the data was damaged. */
    BROKEN,

    /** The other phone isn't showing the same screen, or isn't firl. */
    NOT_READY,

    /** Bluetooth: a firl phone is in range, but not held close enough. */
    TOO_FAR,

    /** Bluetooth: more than one firl phone is close, so it can't tell which to meet. */
    CROWDED,
}
