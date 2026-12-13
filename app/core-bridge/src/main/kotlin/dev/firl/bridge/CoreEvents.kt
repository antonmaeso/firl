package dev.firl.bridge

import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import uniffi.firl_ffi.Event
import uniffi.firl_ffi.EventListener
import uniffi.firl_ffi.FirlNodeInterface

/**
 * Starts the core's background work on [node] and hands its events out as a
 * Flow. Start it once per opened phone: starting again replaces the
 * listener (ADR 0035).
 *
 * The core calls the listener on its own thread and expects a quick return,
 * so events go into a buffer; a collector that falls far behind loses the
 * oldest ones and should read the chat again (every event says which).
 */
class CoreEvents(private val node: FirlNodeInterface, buffer: Int = 256) {
    private val flow = MutableSharedFlow<Event>(
        extraBufferCapacity = buffer,
        onBufferOverflow = BufferOverflow.DROP_OLDEST,
    )

    /** Every event from now on. */
    val events: SharedFlow<Event> = flow.asSharedFlow()

    /** Starts the background work and the events. */
    fun start() {
        node.start(object : EventListener {
            override fun onEvent(event: Event) {
                flow.tryEmit(event)
            }
        })
    }
}
