package dev.firl.feature.settings

import dev.firl.domain.Change
import dev.firl.domain.DebugEvent
import dev.firl.domain.DebugLog
import dev.firl.domain.KeyPlace
import dev.firl.domain.MovePending
import dev.firl.domain.KeyProtection
import dev.firl.domain.FirlProblem
import dev.firl.domain.MailReport
import dev.firl.domain.MailSettings
import dev.firl.domain.MailWith
import dev.firl.domain.Messenger
import dev.firl.domain.OwnProfile
import dev.firl.domain.Person
import dev.firl.domain.PhoneOpener
import dev.firl.domain.PhoneSession
import dev.firl.domain.Photo
import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.platform.Appearance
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
        override var appearance = Appearance.SYSTEM
        override var ownName: String? = null
        override var welcomed = true
        override var ownPhoto: ByteArray? = null
    }

    @Test
    fun showsWhatOthersSeeAndCountsPeopleMet() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(
            YouState(
                phone.me.firstName,
                0,
                "http://192.168.1.50:3340",
                key = "Software key (dev build)",
                recovery = phone.recovery,
                mail = MailSettings(),
            ),
            model.ui.value,
        )
        val ana = Person("bb", "contact-bb", false)
        phone.contacts += ana
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals(1, model.ui.value.met)
    }

    @Test
    fun showsWhereTheKeyLivesAndWhyItIsNotChecked() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        phone.key = KeyProtection(KeyPlace.STRONGBOX, attested = true)
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals("In a separate security chip (StrongBox), checked", model.ui.value.key)
        phone.key = KeyProtection(KeyPlace.UNPROVEN, attested = false, problem = "the bootloader is unlocked or the OS isn't verified")
        model.refresh()
        runCurrent()
        assertEquals("Not checked: the bootloader is unlocked or the OS isn't verified", model.ui.value.key)
    }

    @Test
    fun theSizesOfFriendsMailCanBeChosen() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        model.chooseMailTotal(25)
        runCurrent()
        model.chooseLargestMail(4)
        runCurrent()
        assertEquals(MailSettings(true, 25, 4), phone.keptMail)
        assertEquals(phone.keptMail, model.ui.value.mail)
        phone.refuse = FirlProblem(FirlProblem.Kind.FAILED, "disk full")
        model.chooseMailTotal(1)
        runCurrent()
        assertNotNull(model.ui.value.problem)
        assertEquals(25, model.ui.value.mail?.totalMb)
    }

    @Test
    fun turningMailOffAsksFirstWhileSomeoneRelies() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val ana = Person("bb", "Ana", false)
        val bo = Person("cc", "Bo", false)
        phone.contacts += listOf(ana, bo)
        phone.mail[ana.id] = MailWith(iHold = true)
        phone.mail[bo.id] = MailWith(asksMe = true)
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(listOf("Ana") to listOf("Bo"), model.ui.value.holdsFor to model.ui.value.mailAsks)
        model.holdMail(false)
        runCurrent()
        assertTrue(model.ui.value.turningMailOff && phone.keptMail.on)
        model.keepMailOn()
        model.turnMailOff()
        runCurrent()
        assertTrue(phone.keptMail.on, "not without asking")
        model.holdMail(false)
        model.turnMailOff()
        runCurrent()
        assertFalse(phone.keptMail.on || model.ui.value.turningMailOff)
        assertEquals(emptyList(), model.ui.value.holdsFor + model.ui.value.mailAsks)
        model.holdMail(true)
        runCurrent()
        assertTrue(phone.keptMail.on)
    }

    @Test
    fun onlyADevBuildHasAMailboxMonitor() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertFalse(model.ui.value.hasMailMonitor)
        model.readMailMonitor()
        runCurrent()
        assertNull(model.ui.value.mailReport)

        phone.mailReport = MailReport(held = listOf("Ana: 1 letter, 1 KB"))
        model.refresh()
        runCurrent()
        assertTrue(model.ui.value.hasMailMonitor)
        assertNull(model.ui.value.mailReport, "closed until opened")
        model.readMailMonitor()
        runCurrent()
        assertEquals(phone.mailReport, model.ui.value.mailReport)
        phone.mailReport = MailReport()
        model.refresh()
        runCurrent()
        assertEquals(MailReport(), model.ui.value.mailReport, "follows while open")
        model.closeMailMonitor()
        model.refresh()
        runCurrent()
        assertNull(model.ui.value.mailReport)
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

    @Test
    fun theLookFollowsThePhoneUntilLightOrDarkIsChosen() = runTest(main.dispatcher) {
        settings.appearance = Appearance.DARK
        val model = YouViewModel(FakeMessenger(), PhoneSession(Opener), settings, main.dispatcher)
        assertEquals(Appearance.DARK, model.ui.value.appearance, "the saved choice is shown")
        model.chooseAppearance(Appearance.LIGHT)
        assertEquals(Appearance.LIGHT, settings.appearance)
        assertEquals(Appearance.LIGHT, model.ui.value.appearance)
        model.chooseAppearance(Appearance.SYSTEM)
        assertEquals(Appearance.SYSTEM, settings.appearance)
    }

    @Test
    fun systemFollowsThePhoneAndLightOrDarkDoNot() {
        assertTrue(Appearance.SYSTEM.isDark(systemDark = true))
        assertFalse(Appearance.SYSTEM.isDark(systemDark = false))
        assertFalse(Appearance.LIGHT.isDark(systemDark = true))
        assertTrue(Appearance.DARK.isDark(systemDark = false))
        assertEquals(Appearance.SYSTEM, Appearance.fromName(null), "nothing saved yet")
        assertEquals(Appearance.SYSTEM, Appearance.fromName("SEPIA"), "unknown")
        assertEquals(Appearance.DARK, Appearance.fromName("DARK"))
    }

    /** Roadmap 3.2, screen 8: whether recovery is set up, read again as it changes. */
    @Test
    fun recoveryIsShownAsItIs() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(RecoveryStatus(RecoveryState.NotSetUp, canRecover = true), model.ui.value.recovery)
        phone.recovery = RecoveryStatus(RecoveryState.Recovering(5, needsWords = false), canRecover = false)
        phone.emit(Change.ContactAdded(Person("bb", "contact-bb", false)))
        runCurrent()
        assertEquals(RecoveryStatus(RecoveryState.Recovering(5, needsWords = false), canRecover = false), model.ui.value.recovery)
    }

    /** ADR 0065: a new name or photo goes to the phone at once, for the next meetings. */
    @Test
    fun theOwnPhotoCanBeChangedAndThePhoneIsTold() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val session = PhoneSession({ OwnProfile(settings.ownName, settings.ownPhoto?.let(::Photo)) }, { phone })
        session.open(null)
        val model = YouViewModel(phone, session, settings, main.dispatcher)
        runCurrent()
        model.photoPicked(byteArrayOf(4, 5))
        assertEquals(listOf<Byte>(4, 5), settings.ownPhoto?.toList())
        assertEquals(Photo(byteArrayOf(4, 5)), phone.profile?.second)
        model.editName()
        model.nameChanged("Sam")
        model.saveName()
        assertEquals("Sam" to Photo(byteArrayOf(4, 5)), phone.profile)
        model.photoFailed()
        assertTrue(model.ui.value.photoProblem)
        model.removePhoto()
        assertEquals("Sam" to null, phone.profile)
        assertNull(model.ui.value.ownPhoto)
        assertFalse(model.ui.value.photoProblem)
    }

    @Test
    fun theOwnNameCanBeChanged() = runTest(main.dispatcher) {
        settings.ownName = "Sam"
        val model = YouViewModel(FakeMessenger(), PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals("Sam", model.ui.value.ownName)
        model.editName()
        assertEquals("Sam", model.ui.value.editingName)
        model.nameChanged("  Samantha ")
        model.saveName()
        assertEquals("Samantha", settings.ownName)
        assertEquals("Samantha" to null, model.ui.value.ownName to model.ui.value.editingName)
        model.editName()
        model.nameChanged(" ")
        model.saveName()
        assertNull(settings.ownName)
        assertNull(model.ui.value.ownName)
        model.editName()
        model.nameChanged("x")
        model.keepName()
        assertNull(settings.ownName)
    }

    /** Dev builds only (ADR 0063 part 8): the clock moves on a day per tap. */
    @Test
    fun theDevClockMovesOnADayATime() = runTest(main.dispatcher) {
        val phone = FakeMessenger().apply { hasDevClock = true }
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(0, model.ui.value.clockAheadHours)
        model.moveClockOn()
        model.moveClockOn()
        assertEquals(48, model.ui.value.clockAheadHours)
        assertEquals(48, phone.aheadHours)
    }

    /** Dev builds only (ADR 0066): how many friends must vouch, 3 → 2 → 1 → 3. */
    @Test
    fun theDevVouchCountGoesDownThenBackTo3() = runTest(main.dispatcher) {
        val phone = FakeMessenger().apply { hasDevClock = true }
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(3, model.ui.value.vouchesNeeded)
        model.nextVouchesNeeded()
        assertEquals(2, model.ui.value.vouchesNeeded)
        model.nextVouchesNeeded()
        assertEquals(1, phone.vouchesNeeded)
        model.nextVouchesNeeded()
        assertEquals(3, model.ui.value.vouchesNeeded)
    }

    /** 🔒 A release build has no vouch count to lower. */
    @Test
    fun aReleaseBuildCantLowerTheVouchCount() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertNull(model.ui.value.vouchesNeeded)
        model.nextVouchesNeeded()
        assertEquals(3, phone.vouchesNeeded)
    }

    /** 🔒 A release build has no clock to move. */
    @Test
    fun aReleaseBuildHasNoClockToMove() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertNull(model.ui.value.clockAheadHours)
        model.moveClockOn()
        assertEquals(0, phone.aheadHours)
    }

    /** K153: a move the owner didn't make is shown, and can be cancelled. */
    @Test
    fun aMoveTheOwnerDidntMakeCanBeCancelled() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        phone.pending = MovePending(Person("nn", "New", false), listOf(Person("bb", "Ana", false)), 1_000L)
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(listOf("Ana"), model.ui.value.move?.friends)
        model.cancelMove()
        runCurrent()
        assertNull(model.ui.value.move)
        assertEquals(1, phone.cancelled)
    }

    /** K153: "It's me" keeps the move and takes the question away. */
    @Test
    fun aMoveTheOwnerKeepsIsNotAskedAboutAgain() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        phone.pending = MovePending(Person("nn", "New", false), listOf(Person("bb", "Ana", false)), 1_000L)
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        model.keepMove()
        runCurrent()
        assertNull(model.ui.value.move)
        assertEquals(1, phone.kept)
        assertEquals(0, phone.cancelled)
    }

    @Test
    fun showsTheRecoveryFriends() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        phone.friends += listOf(Person("bb", "Ana", false), Person("cc", "Bo", false))
        val model = YouViewModel(phone, PhoneSession(Opener), settings, main.dispatcher)
        runCurrent()
        assertEquals(listOf("Ana", "Bo"), model.ui.value.friends)
    }

    /** The debug log goes to the app the person picks, and notes a changed relay without its address (ADR 0081). */
    @Test
    fun theDebugLogCanBeShared() = runTest(main.dispatcher) {
        val log = DebugLog(null)
        log.note(DebugEvent.APP_STARTED, count = 7)
        val shared = mutableListOf<Pair<String, String>>()
        val model = YouViewModel(FakeMessenger(), PhoneSession(Opener), settings, main.dispatcher, log) { t, x -> shared += t to x }
        runCurrent()
        assertTrue(model.canShareDebugLog)
        model.editRelay()
        model.relayChanged("https://firl.example.org")
        assertTrue(model.saveRelay())
        model.shareDebugLog()
        val (title, text) = shared.single()
        assertEquals("firl debug log", title)
        assertTrue("APP_STARTED 7" in text && "RELAY_CHANGED" in text, text)
        assertFalse("example.org" in text || "192.168" in text, text)
    }

    @Test
    fun withoutALogThereIsNothingToShare() = runTest(main.dispatcher) {
        val model = YouViewModel(FakeMessenger(), PhoneSession(Opener), settings, main.dispatcher)
        assertFalse(model.canShareDebugLog)
        model.shareDebugLog()
    }
}
