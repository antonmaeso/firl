package dev.firl.testing

import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.CodeMeeting
import dev.firl.domain.DevClock
import dev.firl.domain.DevMail
import dev.firl.domain.FirlProblem
import dev.firl.domain.KeyPlace
import dev.firl.domain.KeyProtection
import dev.firl.domain.LostPhone
import dev.firl.domain.MailHelp
import dev.firl.domain.MailReport
import dev.firl.domain.MailSettings
import dev.firl.domain.MailWith
import dev.firl.domain.Meeting
import dev.firl.domain.MeetingState
import dev.firl.domain.Message
import dev.firl.domain.Messenger
import dev.firl.domain.MovePending
import dev.firl.domain.Note
import dev.firl.domain.Person
import dev.firl.domain.Photo
import dev.firl.domain.RecoveryState
import dev.firl.domain.RecoveryStatus
import dev.firl.domain.RecoveryWords
import dev.firl.domain.Unsent
import dev.firl.domain.WordsCheck
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow

/**
 * A phone in memory for view-model tests. Set [refuse] to make commands fail,
 * and [meetsByCode] to false for a release build's phone (ADR 0070).
 */
class FakeMessenger : Messenger, CodeMeeting {
    val me = Person("aa", "me", true)
    val contacts = mutableListOf<Person>()
    val chats = mutableListOf<Chat>()
    val messages = mutableMapOf<String, MutableList<Message>>()
    var refuse: FirlProblem? = null
    /** Whether this phone meets by code, as dev builds do. */
    var meetsByCode = true
    override val byCode: CodeMeeting? get() = if (meetsByCode) this else null
    var codes = 0
    /** What the codes look like. */
    var codeText: (Int) -> String = { "code-$it" }
    /** Codes that complete a meeting at once, and with whom. */
    val codesOf = mutableMapOf<String, Person>()
    /** Codes that say whose they are. */
    val ownerOf = mutableMapOf<String, Person>()
    val taken = mutableListOf<String>()
    /** The names chats were started with: what everyone in them gets. */
    val namesSent = mutableListOf<String>()
    /** If set, [meet] waits for it, like a slow network. */
    var meetWaits: CompletableDeferred<Unit>? = null

    private val flow = MutableSharedFlow<Change>(extraBufferCapacity = 64)
    override val changes: SharedFlow<Change> = flow

    /** Sends a change to whoever listens. */
    suspend fun emit(change: Change) = flow.emit(change)

    override fun me() = me

    /** What [keyProtection] says. */
    var key = KeyProtection(KeyPlace.SOFTWARE, attested = false, problem = "a dev phone with a software key")

    override fun keyProtection() = key
    override fun contacts() = contacts.toList()
    override fun renameContact(id: String, name: String): String {
        refuse?.let { throw it }
        val at = contacts.indexOfFirst { it.id == id }
        val kept = name.trim().ifEmpty { contacts[at].firstName }
        contacts[at] = contacts[at].copy(name = kept)
        return kept
    }

    /** The name and photo last given for meetings (ADR 0065). */
    var profile: Pair<String?, Photo?>? = null

    /** Contacts' photos, by id. */
    val photos = mutableMapOf<String, Photo>()

    override fun setProfile(name: String?, photo: Photo?) {
        refuse?.let { throw it }
        profile = name to photo
    }

    override fun photo(personId: String): Photo? = photos[personId]

    override fun removeContact(id: String) {
        refuse?.let { throw it }
        if (!contacts.removeAll { it.id == id }) throw FirlProblem(FirlProblem.Kind.NOT_FOUND, id)
        chats.replaceAll { c ->
            if (c.members.any { it.id == id }) c.copy(members = c.members - me, active = false) else c
        }
    }

    override fun chats() = chats.sortedWith(compareByDescending<Chat> { it.lastAtSecs }.thenBy { it.name.lowercase() })
    override fun chat(chatId: String) = chats.firstOrNull { it.id == chatId }

    /** Waiting chats (ADR 0064) made, and their chats. */
    val madeChats = mutableMapOf<String, String>()
    override fun madeChat(chatId: String) = madeChats[chatId]

    /** A waiting chat is made as a new one with the same people. */
    fun makeWaiting(waitingId: String): Chat {
        val w = chats.first { it.id == waitingId }
        val chat = w.copy(id = "c${chats.size + 1}", waiting = null)
        chats.remove(w)
        chats += chat
        messages[chat.id] = mutableListOf()
        madeChats[waitingId] = chat.id
        return chat
    }
    /** How far the clock is behind, in seconds (K120). */
    var clockBehind: Long? = null
    override fun clockBehindSecs() = clockBehind
    override fun messages(chatId: String): List<Message> =
        messages[chatId]?.toList() ?: throw FirlProblem(FirlProblem.Kind.NOT_FOUND, chatId)

    override suspend fun createChat(name: String, memberIds: List<String>): Chat {
        refuse?.let { throw it }
        namesSent += name
        val shown = name.ifBlank { contacts.filter { it.id in memberIds }.sortedBy { it.id }.joinToString { it.name } }
        val chat = Chat("c${chats.size + 1}", shown, listOf(me) + contacts.filter { it.id in memberIds }, true)
        chats += chat
        messages[chat.id] = mutableListOf()
        return chat
    }

    override suspend fun addMember(chatId: String, personId: String) {
        refuse?.let { throw it }
        val newcomer = contacts.first { it.id == personId }
        chats.replaceAll { if (it.id == chatId) it.copy(members = it.members + newcomer) else it }
    }

    override fun leaveChat(chatId: String) {
        refuse?.let { throw it }
        if (chats.removeAll { it.id == chatId && it.waiting != null }) return
        chats.replaceAll { if (it.id == chatId) it.copy(members = it.members - me, active = false) else it }
    }

    val notes = mutableMapOf<String, List<Note>>()
    override fun notes(chatId: String): List<Note> = notes[chatId].orEmpty()

    override fun markRead(chatId: String) {
        refuse?.let { throw it }
        chats.replaceAll { if (it.id == chatId) it.copy(unread = 0) else it }
    }

    /** How [send] keeps a message: sent at once by default. Set it to [Unsent.QUEUED] to keep it unsent. */
    var sendsAs: Unsent? = null

    override suspend fun send(chatId: String, text: String) {
        refuse?.let { throw it }
        val list = messages[chatId] ?: throw FirlProblem(FirlProblem.Kind.NOT_FOUND, chatId)
        val id = if (sendsAs == null) "m${list.size + 1}" else "unsent-${list.size + 1}"
        list += Message(id, me, 1_800_000_000L + list.size, text, unsent = sendsAs)
    }

    override fun discardUnsent(chatId: String, messageId: String) {
        refuse?.let { throw it }
        val list = messages[chatId] ?: throw FirlProblem(FirlProblem.Kind.NOT_FOUND, chatId)
        if (!list.removeAll { it.id == messageId && it.unsent != null }) throw FirlProblem(FirlProblem.Kind.NOT_FOUND, messageId)
    }

    override suspend fun catchUp() = Unit

    /** What [touchOffer] gives, by number. */
    var touches = 0

    /** What a touch makes this phone show; null: the other phone dials. */
    var touchShows: Meeting? = null

    /** The meeting on the screen. */
    var shown: Meeting? = null

    /** Who [confirmMeeting] completes the meeting with; null: they still have to. */
    var confirmCompletes: Person? = null

    /** What the touch and meeting calls were, in order. */
    val meetingCalls = mutableListOf<String>()

    override fun touchOffer(): ByteArray {
        refuse?.let { throw it }
        if (shown?.state == MeetingState.COMPARING) throw FirlProblem(FirlProblem.Kind.MEETING_FAILED, "a meeting is under way")
        return byteArrayOf((++touches).toByte())
    }

    override suspend fun touched(theirs: ByteArray): Meeting? {
        refuse?.let { throw it }
        meetingCalls += "touched"
        return touchShows?.also { shown = it }
    }

    override fun meeting(): Meeting? = shown

    override suspend fun confirmMeeting(): Person? {
        refuse?.let { throw it }
        meetingCalls += "confirm"
        val m = shown ?: throw FirlProblem(FirlProblem.Kind.MEETING_FAILED, "no meeting")
        val done = confirmCompletes
        shown = m.copy(state = if (done != null) MeetingState.MET else MeetingState.WAITING_FOR_THEM)
        return done?.also { contacts += it }
    }

    override suspend fun cancelMeeting() {
        meetingCalls += "cancel"
        shown = shown?.copy(state = MeetingState.CANCELLED)
    }

    /** Recovery on this phone; [setUpRecovery] and [recover] change it. */
    var recovery = RecoveryStatus(RecoveryState.NotSetUp, canRecover = true)

    /** How many times [setUpRecovery] made words. */
    var made = 0

    /** The words [setUpRecovery] makes: 24 known words. */
    val recoveryWords = List(24) { "word${it + 1}" }

    /** The words [recover] was given, each time. */
    val recovered = mutableListOf<String>()

    /** If set, [recover] waits for it, like a slow network. */
    var recoverWaits: CompletableDeferred<Unit>? = null

    override fun recovery() = recovery

    override fun setUpRecovery(): RecoveryWords {
        refuse?.let { throw it }
        // Like the core: new words replace old ones only while nobody can have them.
        val replaceable = recovery.canRecover && recovery.state !is RecoveryState.Recovering
        if (recovery.state != RecoveryState.NotSetUp && !replaceable) {
            throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "recovery is already set up")
        }
        made++
        recovery = recovery.copy(state = RecoveryState.SetUp(1_800_000_000))
        return RecoveryWords(recoveryWords)
    }

    /** Like the core: words are known if they're in [recoveryWords]; valid if they're exactly those. */
    override fun checkRecoveryWords(words: String): WordsCheck {
        val list = words.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }.map { it.lowercase() }
        val unknown = list.withIndex().filter { it.value !in recoveryWords }.map { it.index + 1 }
        return WordsCheck(list.size, unknown, list == recoveryWords)
    }

    override suspend fun recover(words: String) {
        refuse?.let { throw it }
        recoverWaits?.await()
        if (!checkRecoveryWords(words).valid) throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "those aren't valid recovery words")
        if (!recovery.canRecover) throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "recover on a new, empty phone")
        recovered += words
        recovery = recovery.copy(state = RecoveryState.Recovering(1_800_000_000, needsWords = false))
    }

    override fun meetCode(): String = codeText(++codes)

    override fun whoseCode(code: String): Person =
        ownerOf[code] ?: throw FirlProblem(FirlProblem.Kind.MEETING_FAILED, "not a meeting code")

    override suspend fun meet(code: String): Person? {
        refuse?.let { throw it }
        taken += code
        meetWaits?.await()
        return codesOf[code]?.also { contacts += it }
    }

    // ---------- friends' mail (ADR 0043) ----------

    /** Holding mail with each contact, by id. */
    val mail = mutableMapOf<String, MailWith>()

    /** The mail settings; [setMailSettings] changes them. */
    var keptMail = MailSettings()

    /** The dev monitor's report; null for a release build's phone. */
    var mailReport: MailReport? = null

    override val devMail: DevMail? get() = mailReport?.let { DevMail { mailReport ?: MailReport() } }

    override fun mailWith(contactId: String) = mail[contactId] ?: MailWith()

    override fun mailRequests() = contacts.filter { mailWith(it.id).asksMe }

    private fun changeMail(id: String, change: (MailWith) -> MailWith) {
        refuse?.let { throw it }
        mail[id] = change(mailWith(id))
    }

    override fun askToHold(contactId: String) = changeMail(contactId) { it.copy(they = MailHelp.ASKED) }

    override fun stopAsking(contactId: String) = changeMail(contactId) {
        it.copy(they = if (it.they == MailHelp.YES) MailHelp.STOPPED else MailHelp.NOT_ASKED)
    }

    /** Like the core: a yes counts only for someone who asked. */
    override fun answerHold(contactId: String, yes: Boolean) = changeMail(contactId) {
        if (it.asksMe) it.copy(asksMe = false, iHold = yes) else it
    }

    override fun stopHolding(contactId: String) = changeMail(contactId) { it.copy(iHold = false) }

    override fun mailSettings() = keptMail

    override fun setMailSettings(settings: MailSettings) {
        refuse?.let { throw it }
        keptMail = settings
        if (!settings.on) mail.replaceAll { _, m -> m.copy(asksMe = false, iHold = false) }
    }

    // ---------- Three Amigos (ADR 0063) ----------

    /** The chosen recovery friends. */
    val friends = mutableListOf<Person>()

    /** The words given with the last choice of friends. */
    var friendsWords: String? = null

    /** Vouches given: (new phone, lost phone). */
    val vouched = mutableListOf<Pair<String, String>>()

    /** The recovery under way on this phone, as the core says it. */
    var lost: LostPhone? = null

    /** Times [askVouches] was called. */
    var asked = 0

    override fun recoveryFriends(): List<Person> = friends.toList()

    override suspend fun chooseRecoveryFriends(contactIds: List<String>, words: String?) {
        refuse?.let { throw it }
        val fewest = if (hasDevClock) vouchesNeeded else 3
        if (contactIds.size < fewest) throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "choose at least $fewest friends")
        friends.clear()
        friends += contactIds.map { id -> contacts.first { it.id == id } }
        friendsWords = words
    }

    override suspend fun vouchFor(newId: String, lostId: String) {
        refuse?.let { throw it }
        vouched += newId to lostId
    }

    override fun lostPhone(): LostPhone? = lost

    /** The move the old phone was asked about (K153), or null. */
    var pending: MovePending? = null

    /** Times [keepMove] was called. */
    var kept = 0

    /** Times [cancelMove] was called. */
    var cancelled = 0

    override fun pendingMove(): MovePending? = pending

    override suspend fun keepMove() {
        refuse?.let { throw it }
        kept++
        pending = null
    }

    override suspend fun cancelMove(): Int {
        refuse?.let { throw it }
        cancelled++
        pending = null
        return 1
    }

    override suspend fun chooseVouchers(friendIds: List<String>) {
        refuse?.let { throw it }
        val l = lost ?: throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "meet one of their friends first")
        if (friendIds.size < l.needed) throw FirlProblem(FirlProblem.Kind.RECOVERY_FAILED, "choose more of their friends")
        lost = l.copy(vouchers = friendIds)
    }

    override suspend fun askVouches() {
        asked++
    }

    /** The dev clock: hours moved on. */
    var aheadHours = 0

    /** The dev setting: how many friends must vouch. */
    var vouchesNeeded = 3

    /** Whether this phone has the dev clock, as dev builds do. */
    var hasDevClock = false

    override val devClock: DevClock?
        get() = if (!hasDevClock) {
            null
        } else {
            object : DevClock {
                override fun moveOn(hours: Int) {
                    aheadHours += hours
                }

                override fun aheadHours() = aheadHours

                override fun vouchesNeeded() = vouchesNeeded

                override fun setVouchesNeeded(n: Int) {
                    vouchesNeeded = if (n in 1..3) n else 3
                }
            }
        }
}
