package dev.firl.feature.settings

import dev.firl.domain.Change
import dev.firl.domain.Person
import dev.firl.platform.Settings
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class YouViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val settings = object : Settings {
        override var relayUrl: String? = "http://192.168.1.50:3340"
    }

    @Test
    fun showsWhatOthersSeeAndCountsPeopleMet() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, settings, main.dispatcher)
        runCurrent()
        assertEquals(YouState(phone.me.firstName, 0, "http://192.168.1.50:3340"), model.ui.value)
        val ana = Person("bb", "contact-bb", false)
        phone.contacts += ana
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals(1, model.ui.value.met)
    }
}
