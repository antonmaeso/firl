package dev.firl.domain

import kotlinx.coroutines.flow.Flow

/**
 * One opened phone, as the screens see it. Queries read the encrypted
 * database: call them off the main thread. Commands throw [FirlProblem].
 */
interface Messenger {
    /** Changes from now on. */
    val changes: Flow<Change>

    /** This phone's owner. */
    fun me(): Person

    /** Everyone met. */
    fun contacts(): List<Person>

    /**
     * Calls a contact [name] on this phone only; blank gives back the name
     * from their key. Returns the name as kept.
     */
    fun renameContact(id: String, name: String): String

    /**
     * Removes a contact and leaves every chat shared with them. Works without
     * a network. Only meeting again undoes it.
     */
    fun removeContact(id: String)

    /** Every chat, the latest first. */
    fun chats(): List<Chat>

    /** One chat, or null. */
    fun chat(chatId: String): Chat?

    /** A chat's messages, oldest first. */
    fun messages(chatId: String): List<Message>

    /** Who started a chat, came and left, in order. */
    fun notes(chatId: String): List<Note>

    /**
     * Starts a chat with [memberIds] (everyone must have met everyone). [name]
     * goes to all of them; if blank, each phone names it after the others.
     */
    suspend fun createChat(name: String, memberIds: List<String>): Chat

    /** Adds a contact to a chat. Everyone in it must have met them. */
    suspend fun addMember(chatId: String, personId: String)

    /** Leaves a chat: it stays, read-only. Works without a network. */
    fun leaveChat(chatId: String)

    /** Everything in a chat that can be read was seen: it's no longer unread. Nobody is told. */
    fun markRead(chatId: String)

    /**
     * Sends [text] to a chat. Returns at once, also without a network: the
     * message is kept on this phone ([Unsent.QUEUED]) and goes in the
     * background, also after a restart.
     */
    suspend fun send(chatId: String, text: String)

    /** Removes one of your messages that wasn't sent (yet), e.g. a refused one. */
    fun discardUnsent(chatId: String, messageId: String)

    /** Asks everyone in reach for news, for a phone that slept. Returns when that's done. */
    suspend fun catchUp()

    /** A code for someone else to take (valid 2 minutes, once). */
    fun meetCode(): String

    /** Whose code this is, to ask before taking it. Nothing is signed or kept. */
    fun whoseCode(code: String): Person

    /**
     * Takes someone else's code. Returns them, or null when they haven't
     * taken this phone's code yet: their turn completes the meeting, and a
     * [Change.ContactAdded] follows, or [Change.MetAgain].
     */
    suspend fun meet(code: String): Person?
}
