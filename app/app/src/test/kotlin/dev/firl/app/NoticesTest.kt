package dev.firl.app

import kotlin.test.assertEquals
import kotlin.test.assertNull
import org.junit.jupiter.api.Test

class NoticesTest {
    /** 🔒 Other apps can start this one with any text. */
    @Test
    fun onlyAChatsIdIsOpened() {
        val id = "0ed6d5bb".repeat(8)
        assertEquals(id, chatToOpen(id))
        for (bad in listOf(null, "", "pals", "../you", "$id/details", "$id\n", id.uppercase(), id.dropLast(1))) {
            assertNull(chatToOpen(bad), "$bad")
        }
    }
}
