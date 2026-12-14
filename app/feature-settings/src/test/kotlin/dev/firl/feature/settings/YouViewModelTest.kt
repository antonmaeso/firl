package dev.firl.feature.settings

import dev.firl.domain.Change
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.domain.PhoneOpener
import dev.firl.domain.PhoneSession
import dev.firl.platform.Settings
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension

private const val PUBLIC = "https://public.relay.test/"

private object Opener : PhoneOpener {
    override val defaultRelay = PUBLIC
    override suspend fun open(relayUrl: String?): Messenger = FakeMessenger()
}

@OptIn(ExperimentalCoroutinesApi::class)
class YouViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val settings = object : Settings {
        override var relayUrl: String? = "http://192.168.1.50:3340"
    }

    @Test
    fun showsWhatOthersSeeAndCountsPeopleMet() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(YouState(phone.me.firstName, 0, "http://192.168.1.50:3340"), model.ui.value)
        val ana = Person("bb", "contact-bb", false)
        phone.contacts += ana
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals(1, model.ui.value.met)
    }

    @Test
    fun theRelayCanBeChangedAndPutBack() = runTest(main.dispatcher) {
        val model = YouViewModel(FakeMessenger(), PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertFalse(model.ui.value.relayIsDefault)
        model.editRelay()
        assertEquals("http://192.168.1.50:3340", model.ui.value.editing)
        assertFalse(model.saveRelay(), "the same: no restart")
        model.editRelay()
        model.relayChanged("pi:3340")
        assertFalse(model.saveRelay())
        assertNotNull(model.ui.value.relayProblem)
        assertEquals("http://192.168.1.50:3340", settings.relayUrl)
        model.relayChanged("  ")
        assertTrue(model.saveRelay())
        assertNull(settings.relayUrl)
        assertNull(model.ui.value.editing)
        model.refresh()
        runCurrent()
        assertEquals(PUBLIC to true, model.ui.value.relay to model.ui.value.relayIsDefault)
    }
}
