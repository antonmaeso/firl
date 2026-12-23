package dev.firl.app

import dev.firl.designsystem.FirlTab
import dev.firl.feature.onboarding.AfterSetup
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals

class RoutesTest {
    @Test
    fun aChatsRouteMatchesItsPattern() {
        assertEquals(Routes.CHAT.replace("{id}", "0ed6d5bb"), Routes.chat("0ed6d5bb"))
        assertEquals(Routes.DETAILS.replace("{id}", "0ed6d5bb"), Routes.details("0ed6d5bb"))
        assertEquals(Routes.PERSON.replace("{id}", "0ed6d5bb"), Routes.person("0ed6d5bb"))
    }

    /** Set-up, meeting and a chat have no tab bar under them. */
    @Test
    fun everyTabHasItsOwnScreen() {
        assertEquals(FirlTab.entries.toSet(), Routes.tabs.keys)
        assertEquals(setOf(Routes.CHATS, Routes.PEOPLE, Routes.YOU), Routes.tabs.values.toSet())
    }

    /** A new phone goes to the welcome, a recovery that forgot its words to the recover screen. */
    @Test
    fun aPhoneJustOpenedGoesWhereItShould() {
        assertEquals(Routes.CHATS, Routes.after(AfterSetup.CHATS))
        assertEquals(Routes.WELCOME, Routes.after(AfterSetup.WELCOME))
        assertEquals(Routes.RECOVER, Routes.after(AfterSetup.RECOVER))
    }

    /** 🔒 Recovery words are never on a screen a screenshot can take (the friends screen may ask for them; the words-and-friends one shows and takes them). */
    @Test
    fun screensWithRecoveryWordsAreSecure() {
        assertEquals(setOf(Routes.WORDS, Routes.RECOVER, Routes.FRIENDS, Routes.REAL_RECOVERY), Routes.secure)
        assertEquals(emptySet(), Routes.secure intersect Routes.tabs.values.toSet())
    }
}
