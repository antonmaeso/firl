package dev.firl.domain

import dev.firl.bridge.CoreEvents
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.flow.map
import uniffi.firl_ffi.Event
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNodeInterface
import uniffi.firl_ffi.checkRecoveryWords
import uniffi.firl_ffi.Chat as CoreChat
import uniffi.firl_ffi.KeyLevel as CoreKeyLevel
import uniffi.firl_ffi.KeyProtection as CoreKeyProtection
import uniffi.firl_ffi.MailHelp as CoreMailHelp
import uniffi.firl_ffi.MailSettings as CoreMailSettings
import uniffi.firl_ffi.MailWith as CoreMailWith
import uniffi.firl_ffi.Meeting as CoreMeeting
import uniffi.firl_ffi.MeetingState as CoreMeetingState
import uniffi.firl_ffi.Message as CoreMessage
import uniffi.firl_ffi.Note as CoreNote
import uniffi.firl_ffi.Person as CorePerson
import uniffi.firl_ffi.RecoveryState as CoreRecoveryState
import uniffi.firl_ffi.RecoveryStatus as CoreRecoveryStatus
import uniffi.firl_ffi.Unsent as CoreUnsent
import uniffi.firl_ffi.What as CoreWhat
import uniffi.firl_ffi.WordsCheck as CoreWordsCheck

/**
 * [Messenger] over the real core. Built against the release library's
 * bindings (ADR 0070), so it can only call what every build has: meeting by
 * touch (ADR 0045), contacts, chats, recovery. The dev variant passes in
 * [devCodes], the dev library's meeting by code (ADR 0033); without them
 * [byCode] is null.
 *
 * [directory]: DHT nodes (`host:port`) to join the directory through (ADR
 * 0047), empty for the usual ones, null for none (then recovery can't
 * begin and friends who moved aren't found). Set before the background work
 * starts. [checkWords] is the core's word check (a function of the library,
 * replaceable in tests).
 */
class FirlMessenger(
    private val node: FirlNodeInterface,
    devCodes: DevCodeCalls? = null,
    directory: List<String>? = emptyList(),
    override val devClock: DevClock? = null,
    override val devMail: DevMail? = null,
    private val checkWords: (String) -> CoreWordsCheck = ::checkRecoveryWords,
) : Messenger {
    init {
        // Without it the phone still works; the You tab says recovery can't start.
        if (directory != null) runCatching { node.useDirectory(directory) }
    }

    private val events = CoreEvents(node).also { it.start() }

    override val changes: Flow<Change> = events.events
        .onEach { if (it is Event.KeyNeeded) runCatching { node.startFriendKeyMakes() } }
        .map { it.toChange() }

    override fun me(): Person = node.me().toDomain()

    override fun keyProtection(): KeyProtection = node.keyProtection().toDomain()

    override fun contacts(): List<Person> = node.contacts().map { it.toDomain() }

    override fun renameContact(id: String, name: String): String = translate { node.renameContact(id, name) }

    override fun removeContact(id: String) = translate { node.removeContact(id) }

    override fun setProfile(name: String?, photo: Photo?) = translate {
        node.setProfile(name.orEmpty(), photo?.jpeg ?: ByteArray(0))
    }

    override fun photo(personId: String): Photo? =
        runCatching { node.photo(personId) }.getOrNull()?.takeIf { it.isNotEmpty() }?.let(::Photo)

    override fun clockBehindSecs(): Long? = node.clockBehindSecs()?.toLong()

    override fun chats(): List<Chat> = node.chats().map { it.toDomain() }
        .sortedWith(compareByDescending<Chat> { it.lastAtSecs }.thenBy { it.name.lowercase() })

    override fun chat(chatId: String): Chat? = chats().firstOrNull { it.id == chatId }

    override fun madeChat(chatId: String): String? = node.madeChat(chatId)

    override fun messages(chatId: String): List<Message> = translate {
        node.messages(chatId).map { it.toDomain() }
    }

    override fun notes(chatId: String): List<Note> = translate { node.notes(chatId).map { it.toDomain() } }

    override suspend fun createChat(name: String, memberIds: List<String>): Chat = translate {
        node.createChat(name, memberIds).toDomain()
    }

    override suspend fun addMember(chatId: String, personId: String) = translate { node.addMember(chatId, personId) }

    override fun leaveChat(chatId: String) = translate { node.leaveChat(chatId) }

    override fun markRead(chatId: String) = translate { node.markRead(chatId) }

    override suspend fun send(chatId: String, text: String) = translate { node.send(chatId, text) }

    override fun discardUnsent(chatId: String, messageId: String) = translate { node.discardUnsent(chatId, messageId) }

    override suspend fun catchUp() = translate { node.catchUp() }

    override fun touchOffer(): ByteArray = translate { node.touchOffer() }

    override suspend fun touched(theirs: ByteArray): Meeting? = translate { node.touched(theirs)?.toDomain() }

    override fun meeting(): Meeting? = node.meeting()?.toDomain()

    override suspend fun confirmMeeting(): Person? = translate { node.confirmMeeting()?.toDomain() }

    override suspend fun cancelMeeting() = node.cancelMeeting()

    override fun recovery(): RecoveryStatus = node.recovery().toDomain()

    override fun setUpRecovery(): RecoveryWords = translate { RecoveryWords(node.setUpRecovery()) }

    override fun checkRecoveryWords(words: String): WordsCheck = checkWords(words).let { c ->
        WordsCheck(c.count.toInt(), c.unknown.map { it.toInt() }, c.valid)
    }

    override suspend fun recover(words: String) = translate { node.recover(words) }

    override fun recoveryFriends(): List<Person> = node.recoveryFriends().map { it.toDomain() }

    override suspend fun chooseRecoveryFriends(contactIds: List<String>, words: String?) =
        translate { node.chooseRecoveryFriends(contactIds, words) }

    override suspend fun vouchFor(newId: String, lostId: String) = translate { node.vouchFor(newId, lostId) }

    override fun lostPhone(): LostPhone? = node.lostPhone()?.let { l ->
        LostPhone(
            lost = l.lost.toDomain(),
            friends = l.friends.map { it.toDomain() },
            needed = l.needed.toInt(),
            vouchers = l.vouchers,
            signed = l.signed,
            done = l.done,
        )
    }

    override suspend fun chooseVouchers(friendIds: List<String>) = translate { node.chooseVouchers(friendIds) }

    override suspend fun askVouches() = node.askVouches()

    override fun mailWith(contactId: String): MailWith = translate { node.mailWith(contactId).toDomain() }

    override fun mailRequests(): List<Person> = node.mailRequests().map { it.toDomain() }

    override fun askToHold(contactId: String) = translate { node.askToHold(contactId) }

    override fun stopAsking(contactId: String) = translate { node.stopAsking(contactId) }

    override fun answerHold(contactId: String, yes: Boolean) = translate { node.answerHold(contactId, yes) }

    override fun stopHolding(contactId: String) = translate { node.stopHolding(contactId) }

    override fun mailSettings(): MailSettings = node.mailSettings().let {
        MailSettings(it.on, it.totalMib.toInt(), it.largestKib.toInt())
    }

    override fun setMailSettings(settings: MailSettings) = translate {
        node.setMailSettings(
            CoreMailSettings(settings.on, settings.totalMb.toUInt(), settings.largestKb.toUInt()),
        )
    }

    override fun pendingMove(): MovePending? = node.pendingMove()?.let { m ->
        MovePending(
            newPhone = m.newPhone.toDomain(),
            friends = m.friends.map { it.toDomain() },
            takesEffectAt = m.takesEffectAt.toLong(),
        )
    }

    override suspend fun keepMove() = translate { node.keepMove() }

    override suspend fun cancelMove(): Int = translate { node.cancelMove().toInt() }

    override val byCode: CodeMeeting? = devCodes?.let(::FirlCodeMeeting)
}

/**
 * The dev library's three calls for meeting by code, which the release
 * library doesn't have (ADR 0033, 0070). Only the dev variant of `:app`
 * implements it, by calling its `FirlNode`; they may throw `FirlException`.
 */
interface DevCodeCalls {
    /** `FirlNode.meetCode()`. */
    fun meetCode(): String

    /** `FirlNode.whoseCode(code)`. */
    fun whoseCode(code: String): CorePerson

    /** `FirlNode.meet(code)`. */
    suspend fun meet(code: String): CorePerson?
}

/** [CodeMeeting] over the dev library: trims what was pasted, and turns errors into [FirlProblem]s. */
private class FirlCodeMeeting(private val calls: DevCodeCalls) : CodeMeeting {
    override fun meetCode(): String = translate { calls.meetCode() }

    override fun whoseCode(code: String): Person = translate { calls.whoseCode(code.trim()).toDomain() }

    override suspend fun meet(code: String): Person? = translate { calls.meet(code.trim())?.toDomain() }
}

internal inline fun <T> translate(f: () -> T): T = try {
    f()
} catch (e: FirlException) {
    throw e.toProblem()
}

internal fun FirlException.toProblem(): FirlProblem = when (this) {
    is FirlException.CannotStart -> FirlProblem(FirlProblem.Kind.CANNOT_START, reason)
    is FirlException.NotFound -> FirlProblem(FirlProblem.Kind.NOT_FOUND, "not found")
    is FirlException.NotAllowed -> FirlProblem(FirlProblem.Kind.NOT_ALLOWED, reason)
    is FirlException.OutOfReach -> FirlProblem(FirlProblem.Kind.OUT_OF_REACH, who)
    is FirlException.MeetingFailed -> FirlProblem(FirlProblem.Kind.MEETING_FAILED, reason)
    is FirlException.CatchingUp -> FirlProblem(FirlProblem.Kind.CATCHING_UP, "catching up")
    is FirlException.RecoveryFailed -> FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, reason)
    is FirlException.UnlockNeeded -> FirlProblem(FirlProblem.Kind.UNLOCK_NEEDED, "unlock needed")
    is FirlException.Failed -> FirlProblem(FirlProblem.Kind.FAILED, reason)
}

internal fun CoreRecoveryStatus.toDomain() = RecoveryStatus(
    state = when (val s = state) {
        is CoreRecoveryState.NotSetUp -> RecoveryState.NotSetUp
        is CoreRecoveryState.SetUp -> RecoveryState.SetUp(s.since.toLong())
        is CoreRecoveryState.Recovering -> RecoveryState.Recovering(s.since.toLong(), s.needsWords)
    },
    canRecover = canRecover,
    hasDirectory = hasDirectory,
)

internal fun CorePerson.toDomain() = Person(id = id, name = name, isMe = isMe)

internal fun CoreMeeting.toDomain() = Meeting(
    id = id.toLong(),
    person = person.toDomain(),
    emoji = emoji.map { Emoji(it.symbol, it.name) },
    photo = photo.takeIf { it.isNotEmpty() }?.let(::Photo),
    state = when (state) {
        CoreMeetingState.COMPARING -> MeetingState.COMPARING
        CoreMeetingState.WAITING_FOR_THEM -> MeetingState.WAITING_FOR_THEM
        CoreMeetingState.MET -> MeetingState.MET
        CoreMeetingState.CANCELLED -> MeetingState.CANCELLED
        CoreMeetingState.EXPIRED -> MeetingState.EXPIRED
    },
)

internal fun CoreChat.toDomain() = Chat(
    id = id,
    name = name,
    members = members.map { it.toDomain() },
    active = active,
    last = last?.toDomain(),
    unread = unread.toInt(),
    lastAtSecs = lastAt.toLong(),
    waiting = waiting?.let { ChatWaiting(it.since.toLong(), it.problem) },
)

internal fun CoreMessage.toDomain() =
    Message(
        id = id,
        author = author.toDomain(),
        sentAtSecs = sentAt.toLong(),
        text = text,
        delivery = delivery?.let { d ->
            Delivery(
                reached = d.reached.toInt(),
                members = d.members.toInt(),
                have = d.have.map { it.toDomain() },
                waiting = d.waiting.map { it.toDomain() },
                withFriend = d.withFriend.map { it.toDomain() },
            )
        },
        unsent = when (unsent) {
            null -> null
            CoreUnsent.QUEUED -> Unsent.QUEUED
            CoreUnsent.REFUSED -> Unsent.REFUSED
        },
    )

internal fun CoreNote.toDomain() = Note(
    id = id,
    by = by.toDomain(),
    atSecs = at.toLong(),
    what = when (val w = what) {
        is CoreWhat.Started -> Note.What.Started
        is CoreWhat.Added -> Note.What.Added(w.person.toDomain())
        is CoreWhat.Left -> Note.What.Left(w.person.toDomain())
    },
    place = place.toInt(),
)

internal fun Event.toChange(): Change = when (this) {
    is Event.ContactAdded -> Change.ContactAdded(contact.toDomain())
    is Event.MetAgain -> Change.MetAgain(contact.toDomain())
    is Event.ContactRenamed -> Change.ContactRenamed(contact.toDomain())
    is Event.ContactRemoved -> Change.ContactRemoved(contact.toDomain())
    is Event.ChatAdded -> Change.ChatAdded(chat.toDomain())
    is Event.ChatChanged -> Change.ChatChanged(chatId)
    is Event.MessageReceived -> Change.MessageReceived(chatId, message.toDomain(), chatName)
    is Event.MeetingChanged -> Change.MeetingChanged
    is Event.KeyNeeded -> Change.KeyNeeded
    is Event.MailChanged -> Change.MailChanged(contact.toDomain())
}

internal fun CoreMailWith.toDomain() = MailWith(
    they = when (they) {
        CoreMailHelp.NOT_ASKED -> MailHelp.NOT_ASKED
        CoreMailHelp.ASKED -> MailHelp.ASKED
        CoreMailHelp.YES -> MailHelp.YES
        CoreMailHelp.NO -> MailHelp.NO
        CoreMailHelp.STOPPED -> MailHelp.STOPPED
    },
    asksMe = asksMe,
    iHold = iHold,
)

/** The core's report on the key, as the screens show it. */
internal fun CoreKeyProtection.toDomain(): KeyProtection = KeyProtection(
    place = when {
        software -> KeyPlace.SOFTWARE
        level == CoreKeyLevel.STRONG_BOX -> KeyPlace.STRONGBOX
        level == CoreKeyLevel.TRUSTED_ENVIRONMENT -> KeyPlace.SECURE_AREA
        else -> KeyPlace.UNPROVEN
    },
    attested = attested,
    problem = problem,
)
