package dev.firl.feature.onboarding

import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.domain.PhoneSession
import dev.firl.platform.Appearance
import dev.firl.platform.Settings
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import org.junit.jupiter.api.extension.RegisterExtension

private class MemorySettings(
    override var relayUrl: String? = null,
    override var appearance: Appearance = Appearance.SYSTEM,
) : Settings

private const val PUBLIC = "https://public.relay.test/"

private class Opener(val relays: MutableList<String?>) : PhoneOpener {
    override val defaultRelay = PUBLIC
    override suspend fun open(relayUrl: String?): Messenger = FakeMessenger().also { relays += relayUrl }
}

class SetupViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    @Test
    fun startingOpensThePhoneAndRemembersTheRelay() {
        val relays = mutableListOf<String?>()
        val settings = MemorySettings()
        val model = SetupViewModel(PhoneSession { relays += it; FakeMessenger() }, settings)
        assertFalse(model.ui.value.ready, "waits for the person on a first start")
        model.relayChanged(" http://192.168.1.50:3340 ")
        model.open()
        assertTrue(model.ui.value.ready)
        assertEquals(listOf<String?>("http://192.168.1.50:3340"), relays)
        assertEquals("http://192.168.1.50:3340", settings.relayUrl)
    }

    @Test
    fun theNextStartOpensAtOnce() {
        val model = SetupViewModel(PhoneSession { FakeMessenger() }, MemorySettings("http://pi:3340"))
        assertTrue(model.ui.value.ready)
    }

    /** ADR 0040: a dev build needs no typing. */
    @Test
    fun theBuildsOwnRelayIsUsedWithoutAsking() {
        val relays = mutableListOf<String?>()
        val settings = MemorySettings()
        val model = SetupViewModel(PhoneSession(Opener(relays)), settings)
        assertTrue(model.ui.value.ready)
        assertEquals(listOf<String?>(PUBLIC), relays)
        assertEquals(null, settings.relayUrl, "not a choice of theirs")
    }

    @Test
    fun aChosenRelayGoesBeforeTheBuildsOwn() {
        val relays = mutableListOf<String?>()
        SetupViewModel(PhoneSession(Opener(relays)), MemorySettings("http://pi:3340"))
        assertEquals(listOf<String?>("http://pi:3340"), relays)
    }

    @Test
    fun aRelayWithoutSchemeIsRefused() {
        var opened = false
        val model = SetupViewModel(PhoneSession { opened = true; FakeMessenger() }, MemorySettings())
        model.relayChanged("192.168.1.50:3340")
        model.open()
        assertFalse(opened)
        assertNotNull(model.ui.value.problem)
    }

    @Test
    fun aFailureIsShownAndCanBeRetried() {
        var fail = true
        val model = SetupViewModel(
            PhoneSession { if (fail) throw FirlProblem(FirlProblem.Kind.CANNOT_START, "no network") else FakeMessenger() },
            MemorySettings(),
        )
        model.open()
        assertEquals("Couldn't start: no network", model.ui.value.problem)
        assertFalse(model.ui.value.opening)
        fail = false
        model.open()
        assertTrue(model.ui.value.ready)
    }
}
