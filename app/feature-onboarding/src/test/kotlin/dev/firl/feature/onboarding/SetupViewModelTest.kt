package dev.firl.feature.onboarding

import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.domain.PhoneSession
import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.platform.Appearance
import dev.firl.platform.Settings
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlinx.coroutines.CompletableDeferred
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import org.junit.jupiter.api.extension.RegisterExtension

internal class MemorySettings(
    override var relayUrl: String? = null,
    override var appearance: Appearance = Appearance.SYSTEM,
    override var ownName: String? = null,
    override var welcomed: Boolean = false,
    override var ownPhoto: ByteArray? = null,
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

    /** The opening screen never shows the relay when there is one to use, not even for a moment. */
    @Test
    fun startingNeverShowsTheRelay() {
        val opened = CompletableDeferred<Messenger>()
        val slow = object : PhoneOpener {
            override val defaultRelay = PUBLIC
            override suspend fun open(relayUrl: String?) = opened.await()
        }
        val model = SetupViewModel(PhoneSession(slow), MemorySettings())
        assertTrue(model.ui.value.starting, "from the first frame")
        assertFalse(model.ui.value.asksRelay)
        opened.complete(FakeMessenger())
        assertTrue(model.ui.value.ready)
        assertTrue(model.ui.value.starting, "until the next screen shows")
    }

    /** A failure offers to try again; the relay is asked only if the person wants to change it. */
    @Test
    fun aFailedStartAsksForTheRelayOnlyOnRequest() {
        val failing = object : PhoneOpener {
            override val defaultRelay = PUBLIC
            override suspend fun open(relayUrl: String?): Messenger = throw FirlProblem(FirlProblem.Kind.CANNOT_START, "no network")
        }
        val model = SetupViewModel(PhoneSession(failing), MemorySettings())
        assertFalse(model.ui.value.starting)
        assertNotNull(model.ui.value.problem)
        assertFalse(model.ui.value.asksRelay)
        model.changeRelay()
        assertTrue(model.ui.value.asksRelay)
    }

    @Test
    fun aBuildWithoutARelayAsks() =
        assertTrue(SetupViewModel(PhoneSession { FakeMessenger() }, MemorySettings()).ui.value.asksRelay)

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

    /** Roadmap 3.2: a new phone gets the welcome once; one known to friends never does. */
    @Test
    fun aNewPhoneGoesToTheWelcome() {
        val settings = MemorySettings("http://pi:3340")
        assertEquals(AfterSetup.WELCOME, SetupViewModel(PhoneSession { FakeMessenger() }, settings).ui.value.next)
        settings.welcomed = true
        assertEquals(AfterSetup.CHATS, SetupViewModel(PhoneSession { FakeMessenger() }, settings).ui.value.next)
    }

    @Test
    fun wherePhonesGoOnceOpen() {
        val new = RecoveryStatus(RecoveryState.NotSetUp, canRecover = true)
        val known = RecoveryStatus(RecoveryState.SetUp(1), canRecover = false)
        assertEquals(AfterSetup.WELCOME, afterSetup(new, welcomed = false))
        assertEquals(AfterSetup.WELCOME, afterSetup(new.copy(state = RecoveryState.SetUp(1)), welcomed = false), "words not checked yet")
        assertEquals(AfterSetup.CHATS, afterSetup(new, welcomed = true))
        assertEquals(AfterSetup.CHATS, afterSetup(known, welcomed = false), "an older install with friends")
        val forgot = RecoveryStatus(RecoveryState.Recovering(1, needsWords = true), canRecover = true)
        assertEquals(AfterSetup.RECOVER, afterSetup(forgot, welcomed = true))
        assertEquals(AfterSetup.RECOVER, afterSetup(forgot, welcomed = false))
        val found = forgot.copy(state = RecoveryState.Recovering(1, needsWords = false))
        assertEquals(AfterSetup.CHATS, afterSetup(found, welcomed = false))
    }
}
