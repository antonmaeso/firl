package dev.firl.app

import org.junit.jupiter.api.Test
import kotlin.test.assertEquals

class RoutesTest {
    @Test
    fun aChatsRouteMatchesItsPattern() {
        assertEquals(Routes.CHAT.replace("{id}", "0ed6d5bb"), Routes.chat("0ed6d5bb"))
    }
}
