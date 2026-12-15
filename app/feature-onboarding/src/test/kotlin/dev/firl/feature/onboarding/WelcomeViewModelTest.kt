package dev.firl.feature.onboarding

import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class WelcomeViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher()

    @Test
    fun theNameIsKeptOnThisPhone() {
        val settings = MemorySettings()
        val model = WelcomeViewModel(settings)
        model.nameChanged("  Sam  ")
        model.next()
        assertEquals("Sam", settings.ownName)
        assertEquals(WelcomeStep.WORDS, model.ui.value.step)
        model.back()
        model.nameChanged(" ")
        model.next()
        assertNull(settings.ownName, "blank: none")
        model.nameChanged("é".repeat(99))
        assertEquals(40, model.ui.value.name.length)
    }

    @Test
    fun theNameCanBeSkippedAndTheWordsLeftForLater() {
        val settings = MemorySettings(ownName = "Ana")
        val model = WelcomeViewModel(settings)
        assertEquals("Ana", model.ui.value.name, "shown again")
        model.nameChanged("Bo")
        model.skipName()
        assertEquals("Ana", settings.ownName, "skipping keeps nothing")
        assertFalse(settings.welcomed)
        model.later()
        assertTrue(settings.welcomed)
        assertTrue(model.ui.value.done)
    }
}
