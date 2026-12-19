package dev.firl.feature.recovery

import dev.firl.domain.FirlProblem
import dev.firl.domain.Person
import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class FriendsViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val cy = Person("dd", "Cy", false)
    private val di = Person("ee", "Di", false)
    private val phone = FakeMessenger().apply { contacts += listOf(di, bo, ana, cy) }

    private fun model() = FriendsViewModel(phone, main.dispatcher)

    @Test
    fun threeFriendsAtLeastAreSaved() {
        val model = model()
        assertEquals(listOf("Ana", "Bo", "Cy", "Di"), model.ui.value.contacts.map { it.name })
        model.toggle(ana.id)
        model.toggle(bo.id)
        assertFalse(model.ui.value.canSave, "two aren't enough")
        model.save()
        assertTrue(phone.friends.isEmpty())
        model.toggle(cy.id)
        model.save()
        assertEquals(setOf(ana, bo, cy), phone.friends.toSet())
        assertTrue(model.ui.value.saved)
        assertNull(phone.friendsWords, "no words set up, none given")
    }

    /** Dev builds (ADR 0066): with 1 set as the vouches needed, one friend is enough. */
    @Test
    fun aDevBuildSetToOneSavesOneFriend() {
        phone.hasDevClock = true
        phone.vouchesNeeded = 1
        val model = model()
        assertEquals(1, model.ui.value.fewest)
        model.toggle(ana.id)
        model.save()
        assertEquals(listOf(ana), phone.friends)
    }

    @Test
    fun theFriendsChosenBeforeAreTicked() {
        phone.friends += listOf(ana, bo, cy)
        val model = model()
        assertEquals(setOf(ana.id, bo.id, cy.id), model.ui.value.chosen)
        model.toggle(bo.id)
        assertEquals(setOf(ana.id, cy.id), model.ui.value.chosen)
    }

    /** With recovery words set up, they're asked for, so they stay valid. */
    @Test
    fun recoveryWordsSetUpAreAskedFor() {
        phone.recovery = RecoveryStatus(RecoveryState.SetUp(100), canRecover = false, hasDirectory = true)
        val model = model()
        assertTrue(model.ui.value.needsWords)
        listOf(ana, bo, cy).forEach { model.toggle(it.id) }
        assertFalse(model.ui.value.canSave)
        model.wordsChanged(" word1 word2 ")
        model.save()
        assertEquals("word1 word2", phone.friendsWords)
        assertEquals("", model.ui.value.words, "not kept")
        assertFalse(model.ui.value.toString().contains("word1"), "🔒 never in the state's text")
    }

    @Test
    fun aRefusalIsShown() {
        phone.refuse = FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "the device key didn't sign")
        val model = model()
        listOf(ana, bo, cy).forEach { model.toggle(it.id) }
        model.save()
        assertFalse(model.ui.value.saved)
        assertTrue(model.ui.value.problem != null)
    }
}
