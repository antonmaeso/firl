package dev.firl.app

import dev.firl.designsystem.FirlTab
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
}
