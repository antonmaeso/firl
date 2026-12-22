package dev.firl.platform

/**
 * The steps of a touch over Bluetooth, for the debug log (ADR 0081, ADR
 * 0068): a fixed name and at most a number, so nothing about a person can
 * get in.
 */
enum class TouchStep {
    /** Listening started (advert, scan, GATT server). */
    OPENED,

    /** Listening stopped. */
    CLOSED,

    /** Android refused to advertise; the number is its error code. */
    ADVERT_FAILED,

    /** Android refused to scan; the number is its error code. */
    SCAN_FAILED,

    /** Every 2 s while phones are heard: the loudest one's path loss in dB (median of the last 3 s). */
    LOSS,

    /** Phones heard, none close enough; the number is the loudest one's path loss in dB. */
    TOO_FAR,

    /** More than one phone close. */
    CROWDED,

    /** This phone dials the close one. */
    DIAL,

    /** The dialled phone answered the connection. */
    CONNECTED,

    /** The MTU agreed. */
    MTU,

    /** No MTU answer in time: going on without it. */
    MTU_WAIT_OVER,

    /** The other phone's firl service found. */
    SERVICES,

    /** No firl service on the other phone (not on Meet someone yet); the number is Android's status. */
    NO_SERVICE,

    /** This phone's frame was written; the number is its chunks. */
    SENT,

    /** The other phone's frame was read whole; the number is its bytes. */
    GOT,

    /** A dial failed; the number is Android's GATT status. */
    DIAL_FAILED,

    /** A dial took too long and was dropped. */
    DIAL_TIMED_OUT,

    /** As the dialled phone: the dialler's frame arrived whole and was accepted. */
    ANSWERED,

    /** As the dialled phone: a frame refused; the number says why (1 not close, 2 busy comparing, 3 damaged). */
    REFUSED,

    /** Both phones have each other's touch: handed to the meeting. */
    SWAPPED,
}

/** Where a [PhoneTouch] notes its [TouchStep]s; the app writes them to the debug log. */
fun interface TouchLog {
    /** Notes [step], with [number] if it has one. Called on any thread. */
    fun note(step: TouchStep, number: Long?)

    companion object {
        /** Notes nothing. */
        val NONE = TouchLog { _, _ -> }
    }
}
