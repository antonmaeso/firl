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

    /** ADR 0065: the name and photo are kept, and the phone is told each time. */
    @Test
    fun theNameAndPhotoGoToThePhone() {
        val settings = MemorySettings()
        var told = 0
        val model = WelcomeViewModel(settings) { told++ }
        model.photoPicked(byteArrayOf(1, 2))
        assertEquals(listOf<Byte>(1, 2), settings.ownPhoto?.toList())
        assertEquals(listOf<Byte>(1, 2), model.ui.value.photo?.toList())
        model.photoFailed()
        assertTrue(model.ui.value.photoProblem)
        assertEquals(listOf<Byte>(1, 2), settings.ownPhoto?.toList(), "a failed pick keeps the photo")
        model.nameChanged("Sam")
        model.next()
        model.back()
        model.removePhoto()
        assertNull(settings.ownPhoto)
        assertFalse(model.ui.value.photoProblem)
        assertEquals(3, told)
        assertNull(WelcomeViewModel(settings).ui.value.photo)
        settings.ownPhoto = byteArrayOf(3)
        assertEquals(listOf<Byte>(3), WelcomeViewModel(settings).ui.value.photo?.toList(), "shown again")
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
