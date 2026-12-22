package dev.firl.testing

import dev.firl.platform.HardwareKeyOps
import dev.firl.platform.KeyOpAnswer
import dev.firl.platform.KeyOperation

/** Records the operations started; the test answers them by hand, as the person would. */
class FakeHardwareKeyOps : HardwareKeyOps {
    val started = mutableListOf<Pair<String, KeyOperation>>()
    private val pending = mutableMapOf<String, (String, KeyOpAnswer) -> Unit>()

    override fun start(requestId: String, operation: KeyOperation, onAnswer: (String, KeyOpAnswer) -> Unit) {
        started += requestId to operation
        pending[requestId] = onAnswer
    }

    /** The person answered (or dismissed) the prompt for [requestId]. */
    fun answer(requestId: String, answer: KeyOpAnswer) {
        pending.remove(requestId)?.invoke(requestId, answer)
    }
}
