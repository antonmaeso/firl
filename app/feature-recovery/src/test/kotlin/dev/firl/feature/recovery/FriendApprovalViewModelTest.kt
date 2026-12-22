package dev.firl.feature.recovery

import dev.firl.domain.ShareKind
import dev.firl.domain.ShareRequest
import dev.firl.testing.FakeWordsRecovery
import dev.firl.testing.MainDispatcher
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class FriendApprovalViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private val phone = FakeWordsRecovery().apply {
        requests += ShareRequest("r1", "Ana", ShareKind.ENROL)
        requests += ShareRequest("r2", "Bo", ShareKind.RECOVER)
    }

    private fun model() = FriendApprovalViewModel(phone, main.dispatcher)

    @Test
    fun notNowHidesTheRequestEvenThoughTheCoreKeepsIt() {
        val model = model()
        model.refresh()
        assertTrue(model.ui.value.requests.any { it.request.id == "r1" })
        model.decline("r1")
        model.refresh()
        assertTrue(model.ui.value.requests.none { it.request.id == "r1" })
    }

    @Test
    fun aPhoneThatIsTooOldRefusesToHelpAndSaysWhy() {
        phone.friendTooOld = true
        val model = model()
        model.refresh()
        assertTrue(model.ui.value.tooOld)
    }

    @Test
    fun requestsAreListedWithTheirKind() {
        val model = model()
        assertEquals(listOf("r1", "r2"), model.ui.value.requests.map { it.request.id })
        assertEquals("Bo is recovering an account with the words", model.describe(phone.requests[1]))
    }

    @Test
    fun helpStartsTheUnlockAndWaits() {
        val model = model()
        model.help("r1")
        assertEquals(listOf("r1"), phone.answered)
        assertTrue(model.ui.value.requests.first { it.request.id == "r1" }.waiting)
        model.showOutcome("r1", "Answered")
        val r1 = model.ui.value.requests.first { it.request.id == "r1" }
        assertFalse(r1.waiting)
        assertEquals("Answered", r1.outcome)
    }

    @Test
    fun declineDropsTheRequest() {
        val model = model()
        model.decline("r2")
        assertEquals(listOf("r2"), phone.declined)
        assertEquals(listOf("r1"), model.ui.value.requests.map { it.request.id })
    }

    @Test
    fun aChangeFromTheCoreReReadsTheRequests() = runBlocking {
        val model = model()
        phone.requests += ShareRequest("r3", "Cy", ShareKind.ENROL)
        phone.notifyChanged()
        assertEquals(3, model.ui.value.requests.size)
    }
}
