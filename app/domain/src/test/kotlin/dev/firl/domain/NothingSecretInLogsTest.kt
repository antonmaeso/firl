package dev.firl.domain

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse

/** 🔒 K60: printing a model, by mistake or in a crash report, shows nothing anyone wrote. */
class NothingSecretInLogsTest {
    private val ana = Person("bb", "Ana", false)
    private val secret = "meet me at the old mill"
    private val message = Message("m1", ana, 7, secret, Delivery(1, 2))

    @Test
    fun aMessageLeavesOutItsText() {
        assertEquals("Message(m1, by=bb, at=7, delivery=Delivery(reached=1, members=2, have=[], waiting=[], withFriend=[]), unsent=null)", message.toString())
    }

    @Test
    fun whatHoldsAMessageLeavesOutItsTextToo() {
        val chat = Chat("c1", "pals", listOf(ana), true, last = message)
        for (printed in listOf(chat.toString(), Change.MessageReceived("c1", message, "pals").toString(), Change.ChatAdded(chat).toString())) {
            assertFalse(secret in printed, printed)
        }
    }

    @Test
    fun newsLeavesOutWhoAndWhat() {
        assertEquals("News(c1)", News("c1", "Ana", secret).toString())
    }

    @Test
    fun equalityStillSeesTheText() {
        assertFalse(message == message.copy(text = "other"))
    }
}
