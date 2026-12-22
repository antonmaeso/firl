package dev.firl.feature.recovery

import dev.firl.domain.PendingMove
import dev.firl.testing.FakeWordsRecovery
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class OldPhoneViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    @Test
    fun cancellingTheMoveClearsIt() {
        val phone = FakeWordsRecovery().apply {
            moveNow = PendingMove(takesEffectAt = 10_000L, newKeyFingerprint = "7F3A")
        }
        val model = OldPhoneViewModel(phone, main.dispatcher)
        assertEquals("0 hours 0 minutes", model.ui.value.timeLeft(now = 10_000L))
        assertEquals("2 hours 46 minutes", model.ui.value.timeLeft(now = 0L))
        model.cancel()
        assertTrue(model.ui.value.cancelled)
        assertNull(phone.pendingMove())
    }

    @Test
    fun thisIsMeClosesTheWarningAndTheCoreStopsAskingAboutTheMove() {
        val phone = FakeWordsRecovery().apply { moveNow = PendingMove(10_000L, "7F3A") }
        val model = OldPhoneViewModel(phone, main.dispatcher)
        model.keep()
        assertNull(model.ui.value.move)
        assertNull(phone.pendingMove(), "the question goes away; the move is not cancelled")
    }
}
