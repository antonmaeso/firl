package dev.firl.feature.contacts

import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.FirlProblem
import dev.firl.domain.MailHelp
import dev.firl.domain.MailWith
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class PersonViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val phone = FakeMessenger().apply {
        contacts += listOf(ana, bo)
        chats += Chat("1", "both", listOf(me, ana, bo), true)
        chats += Chat("2", "bo only", listOf(me, bo), true)
    }

    @Test
    fun nothingIsRemovedWithoutConfirming() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        assertEquals(listOf("both"), model.ui.value.shared.map { it.name })
        model.remove()
        runCurrent()
        model.ask()
        model.keep()
        model.remove()
        runCurrent()
        assertEquals(listOf(ana, bo), phone.contacts())
        assertFalse(model.ui.value.gone)
    }

    @Test
    fun removingLeavesTheSharedChatsAndClosesTheScreen() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        model.ask()
        assertTrue(model.ui.value.asking)
        model.remove()
        runCurrent()
        assertTrue(model.ui.value.gone)
        assertEquals(listOf(bo), phone.contacts())
        assertEquals(listOf("bo only"), phone.chats().filter { it.active }.map { it.name })
    }

    /** 🔒 ADR 0043: their mail is held only after the owner read what it means and said yes. */
    @Test
    fun holdingTheirMailNeedsAReadQuestionAndAYes() = runTest(main.dispatcher) {
        phone.mail[ana.id] = MailWith(asksMe = true)
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        model.answerMail(true)
        runCurrent()
        assertFalse(phone.mailWith(ana.id).iHold, "the question wasn't open")
        model.readMailRequest()
        model.answerMailLater()
        runCurrent()
        assertEquals(MailWith(asksMe = true), phone.mailWith(ana.id))
        model.readMailRequest()
        model.answerMail(true)
        runCurrent()
        assertEquals(MailWith(iHold = true), model.ui.value.mail)
        model.stopHolding()
        runCurrent()
        assertEquals(MailWith(), model.ui.value.mail)
    }

    @Test
    fun aQuestionTakenBackClosesTheDialog() = runTest(main.dispatcher) {
        phone.mail[ana.id] = MailWith(asksMe = true)
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        model.readMailRequest()
        phone.mail[ana.id] = MailWith()
        phone.emit(Change.MailChanged(ana))
        runCurrent()
        assertFalse(model.ui.value.answeringMail)
    }

    @Test
    fun askingThemToHoldMailAndStopping() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        model.askToHold()
        runCurrent()
        assertEquals(MailHelp.ASKED, model.ui.value.mail.they)
        phone.mail[ana.id] = MailWith(they = MailHelp.YES)
        phone.emit(Change.MailChanged(ana))
        runCurrent()
        assertEquals(MailHelp.YES, model.ui.value.mail.they)
        model.stopAsking()
        runCurrent()
        assertEquals(MailHelp.STOPPED, model.ui.value.mail.they)
        phone.refuse = FirlProblem(FirlProblem.Kind.OUT_OF_REACH, "Ana")
        model.askToHold()
        runCurrent()
        assertNotNull(model.ui.value.problem)
    }

    @Test
    fun aFailureIsShownAndKeepsThem() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        phone.refuse = FirlProblem(FirlProblem.Kind.FAILED, "disk full")
        model.ask()
        model.remove()
        runCurrent()
        assertNotNull(model.ui.value.problem)
        assertFalse(model.ui.value.gone || model.ui.value.removing)
    }

    @Test
    fun theScreenClosesWhenTheyRemoveYou() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        phone.contacts -= ana
        phone.emit(Change.ContactRemoved(ana))
        runCurrent()
        assertTrue(model.ui.value.gone)
    }

    @Test
    fun aNameCanBeGivenAndTakenBack() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        model.editName()
        assertEquals("Ana", model.ui.value.naming)
        model.nameChanged("Ana from work")
        model.saveName()
        runCurrent()
        assertEquals("Ana from work", model.ui.value.person!!.name)
        model.editName()
        model.nameChanged("")
        model.saveName()
        runCurrent()
        assertEquals(ana.firstName, model.ui.value.person!!.name)
        model.editName()
        assertEquals("", model.ui.value.naming, "the key's name isn't offered for editing")
    }

    @Test
    fun itSaysWhoLeavesWhat() {
        assertEquals("You leave the chat you share with Ana. Ana stays in it.", whatRemovingDoes("Ana", 1))
        assertEquals("You leave the 2 chats you share with Ana. Ana stays in them.", whatRemovingDoes("Ana", 2))
    }

    /** Three Amigos (ADR 0063): this contact is the new phone of another. */
    @Test
    fun vouchingNamesWhoseNewPhoneThisIs() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        model.askVouch()
        runCurrent()
        assertEquals(listOf(bo), model.ui.value.vouching, "everyone else, not them")
        model.vouchFor(bo)
        runCurrent()
        assertEquals(listOf(ana.id to bo.id), phone.vouched)
        assertEquals("Bo", model.ui.value.vouchedFor)
    }

    @Test
    fun aRefusedVouchIsShown() = runTest(main.dispatcher) {
        val model = PersonViewModel(phone, ana.id, main.dispatcher)
        runCurrent()
        phone.refuse = FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "they didn't choose you as a recovery friend")
        model.vouchFor(bo)
        runCurrent()
        assertNotNull(model.ui.value.problem)
        assertEquals(null, model.ui.value.vouchedFor)
    }
}
