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

    /** How well this phone's identity key is protected (ADR 0060). No I/O. */
    fun keyProtection(): KeyProtection

    /** Everyone met. */
    fun contacts(): List<Person>

    /**
     * Calls a contact [name] on this phone only; blank gives back the name
     * from their key. Returns the name as kept.
     */
    fun renameContact(id: String, name: String): String

    /**
     * The owner's [name] and [photo], sent to the other person at every
     * meeting from now on (ADR 0065): the other screen shows them next to the
     * emoji, and the new contact gets the name. Blank or null sends none.
     * Kept in memory only: set it when the phone opens and when either
     * changes. Throws [FirlProblem] (`NOT_ALLOWED`) for a photo that isn't a
     * JPEG of at most [Photo.MAX_BYTES].
     */
    fun setProfile(name: String?, photo: Photo?) {}

    /** The photo a contact sent when you last met (ADR 0065), or null. */
    fun photo(personId: String): Photo? = null

    /**
     * Removes a contact and leaves every chat shared with them. Works without
     * a network. Only meeting again undoes it.
     */
    fun removeContact(id: String)

    /** How far this phone's clock seems behind, in seconds, or null (K120). */
    fun clockBehindSecs(): Long? = null

    /** Every chat, the latest first. */
    fun chats(): List<Chat>

    /** One chat, or null. */
    fun chat(chatId: String): Chat?

    /** The chat a waiting one became once it is made (ADR 0064), or null. */
    fun madeChat(chatId: String): String? = null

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

    /**
     * What this phone gives in a touch (ADR 0045): fresh each time, valid a
     * minute, once. Throws [FirlProblem] while emoji are being compared: a
     * touch then is refused.
     */
    fun touchOffer(): ByteArray

    /**
     * The touch gave the other phone's bytes. Returns the meeting to show if
     * this phone ran the handshake; null when the other phone runs it, and a
     * [Change.MeetingChanged] follows.
     */
    suspend fun touched(theirs: ByteArray): Meeting?

    /** The meeting by touch on the screen, if any. */
    fun meeting(): Meeting?

    /**
     * The emoji matched and it's them: signs and tells the other phone.
     * Returns them once both confirmed; null while they still have to (then
     * a [Change.ContactAdded] follows, or [Change.MetAgain]).
     */
    suspend fun confirmMeeting(): Person?

    /** It isn't them (or the emoji differ): the other phone is told, nothing is kept. */
    suspend fun cancelMeeting()

    /** Recovery on this phone: set up or not, recovering, whether it could still recover. */
    fun recovery(): RecoveryStatus

    /**
     * Makes this phone's 24 recovery words (ADR 0008), once: they aren't
     * kept, so they can never be shown again. Show them on a secure screen,
     * never log them. Throws [FirlProblem] (`RECOVERY_FAILED`) if set up already.
     */
    fun setUpRecovery(): RecoveryWords

    /** Checks typed recovery words word by word. Keeps nothing. */
    fun checkRecoveryWords(words: String): WordsCheck

    /**
     * Recovers an old identity on this new phone from its 24 [words] (ADR
     * 0047): friends' phones find it one by one as they come online
     * ([Change.ContactAdded]). Old messages don't come back. Throws
     * [FirlProblem] (`RECOVERY_FAILED`): a typo, or this phone isn't new.
     */
    suspend fun recover(words: String)

    /** The friends chosen to vouch for this phone's owner if they lose it (ADR 0063). */
    fun recoveryFriends(): List<Person> = emptyList()

    /**
     * Chooses at least 3 contacts to vouch for this phone's owner if they
     * lose it (Three Amigos, ADR 0063). [words]: the 24 recovery words if
     * set up (they stay valid), else null. Throws [FirlProblem]
     * (`RECOVERY_FAILED`: fewer than 3, wrong words).
     */
    suspend fun chooseRecoveryFriends(contactIds: List<String>, words: String?) {
        throw UnsupportedOperationException()
    }

    /**
     * [newId], met just now, is the new phone of contact [lostId], who lost
     * theirs: vouch for it (ADR 0063). Throws [FirlProblem]
     * (`RECOVERY_FAILED`: not one of their friends, vouched for another of
     * their phones within 30 days, or their phone can't be reached).
     */
    suspend fun vouchFor(newId: String, lostId: String) {
        throw UnsupportedOperationException()
    }

    /** On a new phone: the Three Amigos recovery under way, or null. */
    fun lostPhone(): LostPhone? = null

    /** On a new phone: which of the lost phone's friends will vouch; those met are asked. */
    suspend fun chooseVouchers(friendIds: List<String>) {
        throw UnsupportedOperationException()
    }

    /** On a new phone: asks the vouchers met so far to sign (after meeting one). */
    suspend fun askVouches() {}

    /** Holding mail between this phone and a contact, both ways (ADR 0043). */
    fun mailWith(contactId: String): MailWith = MailWith()

    /** Contacts who ask this phone to hold their mail and wait for an answer. */
    fun mailRequests(): List<Person> = emptyList()

    /** Asks a contact to hold this phone's mail; their owner decides, and [Change.MailChanged] tells. */
    fun askToHold(contactId: String) {
        throw UnsupportedOperationException()
    }

    /** Stops asking a contact, or has them stop holding this phone's mail. */
    fun stopAsking(contactId: String) {
        throw UnsupportedOperationException()
    }

    /**
     * The owner's answer to a contact who asked this phone to hold their
     * mail. 🔒 Only call it when the owner chose; it's what lets mail in.
     */
    fun answerHold(contactId: String, yes: Boolean) {
        throw UnsupportedOperationException()
    }

    /** Stops holding a contact's mail; they are told. */
    fun stopHolding(contactId: String) {
        throw UnsupportedOperationException()
    }

    /** What this phone holds for friends at most, and whether at all. */
    fun mailSettings(): MailSettings = MailSettings()

    /** Changes that. Turning it off stops holding for everyone: they must ask again. */
    fun setMailSettings(settings: MailSettings) {
        throw UnsupportedOperationException()
    }

    /** How mailboxes are used on this phone, or null: only dev builds have it. */
    val devMail: DevMail? get() = null

    /** On the old phone (K153): a move its friends signed that the owner hasn't decided on, or null. */
    fun pendingMove(): MovePending? = null

    /** On the old phone (K153): the owner says the move is theirs. */
    suspend fun keepMove() {}

    /** On the old phone (K153): cancels the move; returns how many groups got the cancel. */
    suspend fun cancelMove(): Int {
        throw UnsupportedOperationException()
    }

    /** Moving the clock on, or null: only dev builds have it (ADR 0063 part 8). */
    val devClock: DevClock? get() = null

    /**
     * Meeting by a code shown as QR or pasted, or null: only dev builds have
     * it (ADR 0033, 0070). Release builds meet by touch only.
     */
    val byCode: CodeMeeting? get() = null
}

/**
 * Meeting by code (ADR 0033): both phones take each other's code; whoever is
 * second completes it. **Dev builds only:** the release library has none of
 * it (ADR 0070), so a release app's [Messenger.byCode] is null.
 */
interface CodeMeeting {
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

/**
 * **Dev builds only** (ADR 0063 part 8, 0066): moves this phone's clock on,
 * and lowers how many friends must vouch, to try Three Amigos recovery
 * without waiting days or needing three friends' phones. Move every phone in a test on
 * together; the 48-hour rule never changes. A restart puts it back.
 */
interface DevClock {
    /** Moves the clock on by [hours]. */
    fun moveOn(hours: Int)

    /** How many hours it was moved on. */
    fun aheadHours(): Int

    /**
     * How many friends must vouch for a new phone: 3 (the rules), or fewer
     * if set with [setVouchesNeeded] (ADR 0066).
     */
    fun vouchesNeeded(): Int = 3

    /**
     * From now on [n] friends (1 to 3) must vouch, and that many can be
     * chosen (ADR 0066). Every phone in a test must use the same number; kept
     * across restarts.
     */
    fun setVouchesNeeded(n: Int) {}
}

/**
 * **Dev builds only:** looks at how friend mailboxes are used on this phone
 * (ADR 0043). A release app has none: the owner isn't shown whose mail
 * comes and goes, and no log of it is kept.
 */
fun interface DevMail {
    /** What is held, left with friends and passed on now, and the last steps. */
    fun report(): MailReport
}
