package dev.firl.domain

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import uniffi.firl_ffi.Event
import uniffi.firl_ffi.EventListener
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNodeInterface
import uniffi.firl_ffi.Chat as CoreChat
import uniffi.firl_ffi.ChatWaiting as CoreChatWaiting
import uniffi.firl_ffi.KeyLevel as CoreKeyLevel
import uniffi.firl_ffi.KeyProtection as CoreKeyProtection
import uniffi.firl_ffi.Emoji as CoreEmoji
import uniffi.firl_ffi.Meeting as CoreMeeting
import uniffi.firl_ffi.MeetingState as CoreMeetingState
import uniffi.firl_ffi.Delivery as CoreDelivery
import uniffi.firl_ffi.Message as CoreMessage
import uniffi.firl_ffi.MailHelp as CoreMailHelp
import uniffi.firl_ffi.MailSettings as CoreMailSettings
import uniffi.firl_ffi.MailWith as CoreMailWith
import uniffi.firl_ffi.Note as CoreNote
import uniffi.firl_ffi.LostPhone as CoreLostPhone
import uniffi.firl_ffi.Person as CorePerson
import uniffi.firl_ffi.RecoveryState as CoreRecoveryState
import uniffi.firl_ffi.RecoveryStatus as CoreRecoveryStatus
import uniffi.firl_ffi.WordsCheck as CoreWordsCheck
import uniffi.firl_ffi.Unsent as CoreUnsent
import uniffi.firl_ffi.What as CoreWhat
import uniffi.firl_ffi.PendingMove as CorePendingMove

private val ME = CorePerson("aa", "me", true)
private val ANA = CorePerson("bb", "contact-bb", false)

/** The dev library's meeting by code, as the dev variant passes it in. */
private class FakeCodes : DevCodeCalls {
    override suspend fun meet(code: String): CorePerson? = if (code == "their-code") ANA else null
    override fun meetCode() = "my-code"
    override fun whoseCode(code: String): CorePerson =
        if (code == "their-code") ANA else throw FirlException.MeetingFailed("not a meeting code")
}

/** A core that answers from fixed data and records what it was asked. */
internal open class FakeNode : FirlNodeInterface {
    var listener: EventListener? = null
    val sent = mutableListOf<Pair<String, String>>()
    val removed = mutableListOf<String>()
    var refuse: FirlException? = null
    val chat = CoreChat("c1", "pals", listOf(ME, ANA), true, CoreMessage("m1", ANA, 1_800_000_000uL, "hi", null, null), 1u, 1_800_000_000uL, null)

    // Words and friends recovery (ADR 0069): not used by these tests; the core is not built yet.
    override fun answerShareRequest(id: String) = Unit
    override suspend fun askFriendForRecovery(contactId: String) = uniffi.firl_ffi.RecoveryAnswer.Waiting
    override fun attachFriendKey(key: uniffi.firl_ffi.FriendKey) = Unit
    override fun beginWordsSetup(): List<String> = emptyList()
    override fun cancelWordsRecovery() = Unit
    override fun declineShareRequest(id: String) = Unit
    override suspend fun enrolFriend(contactId: String, words: List<String>) = Unit
    override suspend fun finishEnrolment() = Unit
    override fun finishKeyOp(result: uniffi.firl_ffi.KeyOpResult) = Unit
    override suspend fun finishWordsRecovery() = Unit
    override fun setWordsShape(shape: uniffi.firl_ffi.WordsShape) = Unit
    override fun startFriendKeyMakes() = Unit
    override fun startFriendKeyDeletes() = Unit
    override fun wordsKeyChallenge(ownerId: String, salt: ByteArray): ByteArray = ByteArray(32)
    override suspend fun checkSetupWords(words: List<String>): uniffi.firl_ffi.SetupWordsFit =
        uniffi.firl_ffi.SetupWordsFit.DOES_NOT_FIT
    override fun wordsShapeOrDefault(): uniffi.firl_ffi.WordsShape =
        uniffi.firl_ffi.WordsShape(friendsChosen = 5u, wordCount = 6u)
    override fun shareRequests(): List<uniffi.firl_ffi.ShareRequest> = emptyList()
    override fun startWordsRecovery(words: List<String>) = Unit
    override suspend fun recoveryHoldInMeeting() = Unit
    override suspend fun recoveryAskInMeeting(): uniffi.firl_ffi.RecoveryAnswer = uniffi.firl_ffi.RecoveryAnswer.Waiting
    override fun openHelpFor(ownerId: String) = Unit
    override fun wordsMeetingEnd() = Unit
    override fun wordsChatWait(chatId: String): uniffi.firl_ffi.WordsChatWait = uniffi.firl_ffi.WordsChatWait.None
    override fun closeHelp() = Unit
    override fun saveWordsRecovery() = Unit
    override fun resumeWordsRecovery() = Unit
    override fun wordsRecoveryStatus(): uniffi.firl_ffi.WordsRecoveryStatus = throw NotImplementedError("not used here")
    override fun wordsStatus(): uniffi.firl_ffi.WordsStatus = throw NotImplementedError("not used here")

    val calls = mutableListOf<String>()
    override fun pendingMove(): CorePendingMove? = null
    override fun keepMove() {
        calls += "keep move"
    }
    override suspend fun cancelMove(): UInt = 0u
    override suspend fun addMember(chatId: String, contactId: String) {
        refuse?.let { throw it }
        calls += "add $contactId to $chatId"
    }
    override fun leaveChat(chatId: String) {
        refuse?.let { throw it }
        calls += "leave $chatId"
    }
    override fun notes(chatId: String) = listOf(
        CoreNote("n1", ME, 5uL, CoreWhat.Started, 0u),
        CoreNote("n2", ME, 6uL, CoreWhat.Added(ANA), 1u),
        CoreNote("n3", ANA, 7uL, CoreWhat.Left(ANA), 2u),
    )
    override fun madeChat(chatId: String): String? = if (chatId == "waiting-1") "c9" else null
    override fun markRead(chatId: String) {
        calls += "read $chatId"
    }
    override fun clockBehindSecs(): ULong? = 3_600uL
    override fun chats() = listOf(
        CoreChat("c2", "Allotment", listOf(ME, ANA), true, null, 0u, 5uL, null),
        CoreChat("waiting-1", "Zoo", listOf(ANA), true, null, 0u, 6uL, CoreChatWaiting(6uL, null)),
        chat,
    )
    override fun contacts() = listOf(ANA)
    override suspend fun createChat(name: String, contactIds: List<String>): CoreChat {
        refuse?.let { throw it }
        return chat
    }
    override fun me() = ME

    var key = CoreKeyProtection(CoreKeyLevel.STRONG_BOX, true, "Google (RSA)", null, false)

    override fun keyProtection() = key
    var shown: CoreMeeting? = null
    override fun touchOffer(): ByteArray {
        refuse?.let { throw it }
        return byteArrayOf(1, 2)
    }
    override suspend fun touched(theirs: ByteArray): CoreMeeting? {
        refuse?.let { throw it }
        calls += "touched ${theirs.size}"
        return shown
    }
    override fun meeting(): CoreMeeting? = shown
    override suspend fun confirmMeeting(): CorePerson? {
        refuse?.let { throw it }
        calls += "confirm"
        return ANA
    }
    override suspend fun cancelMeeting() {
        calls += "cancel"
    }
    override fun messages(chatId: String): List<CoreMessage> {
        if (chatId != "c1") throw FirlException.NotFound()
        return listOf(CoreMessage("m1", ANA, 1_800_000_000uL, "hi", null, null), CoreMessage("m2", ANA, 1_800_000_001uL, null, null, null))
    }
    override fun renameContact(contactId: String, name: String): String {
        calls += "call $contactId $name"
        return name.trim()
    }
    override fun removeContact(contactId: String) {
        if (contactId != ANA.id) throw FirlException.NotFound()
        removed += contactId
    }
    var profile: Pair<String, ByteArray>? = null
    override fun setProfile(name: String, photo: ByteArray) {
        if (photo.size > 4) throw FirlException.NotAllowed("the photo must be a JPEG of at most 32 KiB")
        profile = name to photo
    }
    override fun photo(contactId: String): ByteArray? = when (contactId) {
        ANA.id -> byteArrayOf(1, 2, 3)
        "cc" -> byteArrayOf()
        else -> throw FirlException.NotFound()
    }
    override fun send(chatId: String, text: String) {
        sent += chatId to text
    }
    override fun discardUnsent(chatId: String, messageId: String) {
        if (messageId != "unsent-1") throw FirlException.NotFound()
        calls += "discard $messageId in $chatId"
    }
    override fun start(listener: EventListener) {
        this.listener = listener
    }
    override suspend fun stop() = Unit
    override suspend fun catchUp() {
        calls += "catch up"
    }
    var directory: List<String>? = null
    var recovery = CoreRecoveryStatus(CoreRecoveryState.NotSetUp, true, false)
    override fun useDirectory(bootstrap: List<String>) {
        refuse?.let { throw it }
        directory = bootstrap
        recovery = recovery.copy(hasDirectory = true)
    }
    override fun recovery() = recovery

    // Friends' mail (ADR 0043)
    var mail = CoreMailWith(CoreMailHelp.NOT_ASKED, true, false)
    var keptMail = CoreMailSettings(true, 5u, 16u)
    override fun mailWith(contactId: String): CoreMailWith {
        if (contactId != ANA.id) throw FirlException.NotFound()
        return mail
    }
    override fun mailRequests() = listOf(ANA)
    override fun askToHold(contactId: String) {
        refuse?.let { throw it }
        calls += "ask $contactId"
    }
    override fun stopAsking(contactId: String) {
        calls += "stop asking $contactId"
    }
    override fun answerHold(contactId: String, yes: Boolean) {
        calls += "answer $contactId $yes"
    }
    override fun stopHolding(contactId: String) {
        calls += "stop holding $contactId"
    }
    override fun mailSettings() = keptMail
    override fun setMailSettings(settings: CoreMailSettings) {
        if (settings.totalMib > 50u) throw FirlException.NotAllowed("TotalOutOfRange")
        keptMail = settings
    }

    // Three Amigos (ADR 0063)
    override fun recoveryFriends() = listOf(ANA)
    override suspend fun chooseRecoveryFriends(contactIds: List<String>, words: String?) {
        refuse?.let { throw it }
        calls += "friends ${contactIds.joinToString()} words=${words != null}"
    }
    override suspend fun vouchFor(newId: String, lostId: String) {
        refuse?.let { throw it }
        calls += "vouch $newId for $lostId"
    }
    var lost: CoreLostPhone? = null
    override fun lostPhone() = lost
    override suspend fun chooseVouchers(friendIds: List<String>) {
        refuse?.let { throw it }
        calls += "vouchers ${friendIds.joinToString()}"
    }
    override suspend fun askVouches() {
        calls += "ask vouches"
    }
    override fun setUpRecovery(): List<String> {
        if (recovery.state != CoreRecoveryState.NotSetUp) throw FirlException.RecoveryFailed("recovery is already set up")
        recovery = recovery.copy(state = CoreRecoveryState.SetUp(5uL))
        return List(24) { "word$it" }
    }
    override suspend fun recover(words: String) {
        refuse?.let { throw it }
        calls += "recover ${words.split(" ").size} words"
        recovery = recovery.copy(state = CoreRecoveryState.Recovering(6uL, false))
    }
}

class FirlMessengerTest {
    /** Three Amigos (ADR 0063): commands reach the core, refusals come back as problems. */
    @Test
    fun recoveryFriendsAndVouchingReachTheCore() = runTest {
        val node = FakeNode()
        val phone = FirlMessenger(node)
        assertEquals(listOf(ANA.id), phone.recoveryFriends().map { it.id })
        phone.chooseRecoveryFriends(listOf("a", "b", "c"), null)
        phone.vouchFor("n", "k")
        phone.chooseVouchers(listOf("a", "b", "c"))
        phone.askVouches()
        assertEquals(
            listOf("friends a, b, c words=false", "vouch n for k", "vouchers a, b, c", "ask vouches"),
            node.calls,
        )
        assertNull(phone.lostPhone())
        node.lost = CoreLostPhone(ME, listOf(ANA), 3u, listOf(ANA.id), emptyList(), false)
        assertEquals(3, phone.lostPhone()?.needed)
        assertEquals(listOf(ANA.id), phone.lostPhone()?.vouchers)
        node.refuse = FirlException.RecoveryFailed("they didn't choose you as a recovery friend")
        val e = assertFailsWith<FirlProblem> { phone.vouchFor("n", "k") }
        assertEquals(FirlProblem.Kind.RECOVERY_FAILED, e.kind)
        assertNull(phone.devClock, "🔒 no dev clock unless the dev build passes one in")
    }

    @Test
    fun recordsBecomePlainModels() {
        val m = FirlMessenger(FakeNode())
        assertEquals(Person("aa", "me", true), m.me())
        assertEquals(listOf("pals", "Zoo", "Allotment"), m.chats().map { it.name }, "the latest first")
        val pals = m.chats().first()
        assertEquals(ChatWaiting(6), m.chat("waiting-1")?.waiting, "a waiting chat (ADR 0064)")
        assertEquals(null, pals.waiting)
        assertEquals("c9", m.madeChat("waiting-1"))
        assertEquals(3_600L, m.clockBehindSecs())
        assertEquals(Triple("hi", 1, 1_800_000_000L), Triple(pals.last?.text, pals.unread, pals.lastAtSecs))
        assertEquals(
            listOf(Message("m1", Person("bb", "contact-bb", false), 1_800_000_000, "hi"), Message("m2", Person("bb", "contact-bb", false), 1_800_000_001, null)),
            m.messages("c1"),
        )
    }

    @Test
    fun theKeyReportBecomesWhereItLives() {
        val node = FakeNode()
        val m = FirlMessenger(node)
        assertEquals(KeyProtection(KeyPlace.STRONGBOX, true), m.keyProtection())
        node.key = CoreKeyProtection(CoreKeyLevel.TRUSTED_ENVIRONMENT, true, "Google Key Attestation CA1", null, false)
        assertEquals(KeyPlace.SECURE_AREA, m.keyProtection().place)
        node.key = CoreKeyProtection(CoreKeyLevel.UNPROVEN, false, null, "the key isn't in secure hardware", false)
        assertEquals(KeyProtection(KeyPlace.UNPROVEN, false, "the key isn't in secure hardware"), m.keyProtection())
        node.key = CoreKeyProtection(CoreKeyLevel.UNPROVEN, false, null, "a dev phone with a software key", true)
        assertEquals("Software key (dev build)", m.keyProtection().forPeople())
    }

    @Test
    fun notesBecomePlainModels() {
        val (me, ana) = Person("aa", "me", true) to Person("bb", "contact-bb", false)
        val expected = listOf(
            Note("n1", me, 5, Note.What.Started, 0),
            Note("n2", me, 6, Note.What.Added(ana), 1),
            Note("n3", ana, 7, Note.What.Left(ana), 2),
        )
        assertEquals(expected, FirlMessenger(FakeNode()).notes("c1"))
    }

    @Test
    fun deliveryIsCountedAndNamed() {
        val cal = CorePerson("cc", "Cal", false)
        val mine = CoreMessage("m3", ME, 1_800_000_002uL, "yes", CoreDelivery(1u, 2u, listOf(ANA), listOf(cal), listOf(cal)), null).toDomain()
        val bb = Person("bb", "contact-bb", false)
        assertEquals(Delivery(1, 2, listOf(bb), listOf(Person("cc", "Cal", false)), listOf(Person("cc", "Cal", false))), mine.delivery)
        assertEquals(null, mine.unsent)
    }

    @Test
    fun unsentMessagesSayWhy() {
        val queued = CoreMessage("unsent-1", ME, 1uL, "later", null, CoreUnsent.QUEUED).toDomain()
        val refused = CoreMessage("unsent-2", ME, 1uL, "no", null, CoreUnsent.REFUSED).toDomain()
        assertEquals(Unsent.QUEUED to Unsent.REFUSED, queued.unsent to refused.unsent)
    }

    @Test
    fun discardingAnUnsentMessageReachesTheCore() {
        val node = FakeNode()
        val m = FirlMessenger(node)
        m.discardUnsent("c1", "unsent-1")
        assertEquals("discard unsent-1 in c1", node.calls.last())
        assertEquals(FirlProblem.Kind.NOT_FOUND, assertFailsWith<FirlProblem> { m.discardUnsent("c1", "m1") }.kind)
    }

    @Test
    fun coreErrorsBecomeProblems() = runTest {
        val node = FakeNode()
        val m = FirlMessenger(node)
        assertEquals(FirlProblem.Kind.NOT_FOUND, assertFailsWith<FirlProblem> { m.messages("nope") }.kind)
        node.refuse = FirlException.NotAllowed("bb and cc haven't met")
        val p = assertFailsWith<FirlProblem> { m.createChat("x", listOf("bb")) }
        assertEquals(FirlProblem.Kind.NOT_ALLOWED, p.kind)
        assertEquals("bb and cc haven't met", p.reason)
    }

    @Test
    fun removingAContactReachesTheCore() {
        val node = FakeNode()
        val m = FirlMessenger(node)
        m.removeContact("bb")
        assertEquals(listOf("bb"), node.removed)
        assertEquals(FirlProblem.Kind.NOT_FOUND, assertFailsWith<FirlProblem> { m.removeContact("cc") }.kind)
        assertEquals(Change.ContactRemoved(Person("bb", "contact-bb", false)), Event.ContactRemoved(ANA).toChange())
    }

    @Test
    fun addingAndLeavingReachTheCore() = runTest {
        val node = FakeNode()
        val m = FirlMessenger(node)
        m.addMember("c1", "bb")
        m.leaveChat("c1")
        m.markRead("c1")
        m.catchUp()
        assertEquals(listOf("add bb to c1", "leave c1", "read c1", "catch up"), node.calls)
        node.refuse = FirlException.NotAllowed("a and b haven't met")
        assertEquals(FirlProblem.Kind.NOT_ALLOWED, assertFailsWith<FirlProblem> { m.addMember("c1", "bb") }.kind)
        assertFailsWith<FirlProblem> { m.leaveChat("c1") }
    }

    @Test
    fun namesReachTheCore() {
        val node = FakeNode()
        assertEquals("Ana", FirlMessenger(node).renameContact("bb", "Ana "))
        assertEquals(listOf("call bb Ana "), node.calls)
        assertEquals(Change.ContactRenamed(Person("bb", "contact-bb", false)), Event.ContactRenamed(ANA).toChange())
    }

    @Test
    fun codesAreTrimmedBeforeMeeting() = runTest {
        val m = FirlMessenger(FakeNode(), FakeCodes()).byCode!!
        assertEquals("bb", m.meet("  their-code\n")?.id)
        assertEquals(null, m.meet("other"))
        assertEquals("my-code", m.meetCode())
    }

    @Test
    fun meetingsByTouchBecomePlainModels() = runTest {
        val node = FakeNode()
        val m = FirlMessenger(node)
        val emoji = listOf(CoreEmoji("🐶", "Dog"), CoreEmoji("🔑", "Key"), CoreEmoji("🌙", "Moon"), CoreEmoji("🚀", "Rocket"))
        node.shown = CoreMeeting(7uL, ANA, ByteArray(0), emoji, CoreMeetingState.COMPARING)
        val shown = m.touched(byteArrayOf(9, 9, 9))
        val bb = Person("bb", "contact-bb", false)
        assertEquals(Meeting(7, bb, listOf(Emoji("🐶", "Dog"), Emoji("🔑", "Key"), Emoji("🌙", "Moon"), Emoji("🚀", "Rocket")), MeetingState.COMPARING), shown)
        assertEquals(shown, m.meeting())
        assertEquals(listOf(1, 2), m.touchOffer().map { it.toInt() })
        assertEquals(bb, m.confirmMeeting())
        m.cancelMeeting()
        assertEquals(listOf("touched 3", "confirm", "cancel"), node.calls)
        // 🔒 The emoji stay out of logs.
        assertEquals("Meeting(7, COMPARING)", shown.toString())
        for ((core, domain) in CoreMeetingState.entries.zip(MeetingState.entries)) {
            node.shown = CoreMeeting(1uL, ANA, byteArrayOf(5), emoji, core)
            assertEquals(domain, m.meeting()?.state)
            assertEquals(Photo(byteArrayOf(5)), m.meeting()?.photo)
        }
        assertEquals(Change.MeetingChanged, Event.MeetingChanged.toChange())
        node.refuse = FirlException.MeetingFailed("touch again")
        assertEquals(FirlProblem.Kind.MEETING_FAILED, assertFailsWith<FirlProblem> { m.touchOffer() }.kind)
        assertEquals(FirlProblem.Kind.MEETING_FAILED, assertFailsWith<FirlProblem> { m.touched(byteArrayOf()) }.kind)
    }

    /** Names and photos for meetings (ADR 0065): sent as given, refused ones become problems. */
    @Test
    fun theOwnersNameAndPhotoGoToTheCore() {
        val node = FakeNode()
        val m = FirlMessenger(node)
        m.setProfile("Ana", Photo(byteArrayOf(1, 2)))
        assertEquals("Ana", node.profile?.first)
        assertEquals(listOf<Byte>(1, 2), node.profile?.second?.toList())
        m.setProfile(null, null)
        assertEquals("", node.profile?.first)
        assertEquals(0, node.profile?.second?.size)
        val big = assertFailsWith<FirlProblem> { m.setProfile("Ana", Photo(ByteArray(9))) }
        assertEquals(FirlProblem.Kind.NOT_ALLOWED, big.kind)
        assertEquals(Photo(byteArrayOf(1, 2, 3)), m.photo("bb"))
        assertEquals(null, m.photo("cc"), "none sent")
        assertEquals(null, m.photo("zz"), "not a contact")
        assertEquals("Photo(3 bytes)", m.photo("bb").toString())
    }

    /** As `firl-node` names a new contact (checked in firl-ffi's two_phones.rs). */
    @Test
    fun peopleCanSeeWhatOthersCallThem() =
        assertEquals("contact-a1b2c3d4", Person("02a1b2c3d4e5f6", "me", true).firstName)

    @Test
    fun aCodeSaysWhoseItIs() {
        val m = FirlMessenger(FakeNode(), FakeCodes()).byCode!!
        assertEquals(Person("bb", "contact-bb", false), m.whoseCode(" their-code "))
        val p = assertFailsWith<FirlProblem> { m.whoseCode("other") }
        assertEquals(FirlProblem.Kind.MEETING_FAILED, p.kind)
    }

    /** A release build has no meeting by code (ADR 0070, K61). */
    @Test
    fun withoutTheDevCallsThereIsNoMeetingByCode() = assertEquals(null, FirlMessenger(FakeNode()).byCode)

    @Test
    fun friendsMailReachesTheCore() {
        val node = FakeNode()
        val m = FirlMessenger(node)
        val ana = Person("bb", "contact-bb", false)
        assertEquals(MailWith(asksMe = true), m.mailWith("bb"))
        assertEquals(FirlProblem.Kind.NOT_FOUND, assertFailsWith<FirlProblem> { m.mailWith("zz") }.kind)
        for ((core, domain) in CoreMailHelp.entries.zip(MailHelp.entries)) {
            node.mail = CoreMailWith(core, false, true)
            assertEquals(MailWith(domain, iHold = true), m.mailWith("bb"))
        }
        assertEquals(listOf(ana), m.mailRequests())
        m.askToHold("bb")
        m.stopAsking("bb")
        m.answerHold("bb", false)
        m.stopHolding("bb")
        assertEquals(listOf("ask bb", "stop asking bb", "answer bb false", "stop holding bb"), node.calls)
        assertEquals(MailSettings(), m.mailSettings(), "the core's defaults are the app's")
        m.setMailSettings(MailSettings(false, 25, 4))
        assertEquals(CoreMailSettings(false, 25u, 4u), node.keptMail)
        val refused = assertFailsWith<FirlProblem> { m.setMailSettings(MailSettings(totalMb = 60)) }
        assertEquals(FirlProblem.Kind.NOT_ALLOWED, refused.kind)
        assertEquals(Change.MailChanged(ana), Event.MailChanged(ANA).toChange())
        // 🔒 A release build has no mailbox monitor.
        assertEquals(null, m.devMail)
    }

    @Test
    fun recoveryReachesTheCore() = runTest {
        val node = FakeNode()
        val m = FirlMessenger(node, directory = listOf("192.168.1.50:6881"))
        assertEquals(listOf("192.168.1.50:6881"), node.directory, "the directory is set up when opened")
        assertEquals(RecoveryStatus(RecoveryState.NotSetUp, canRecover = true, hasDirectory = true), m.recovery())
        val words = m.setUpRecovery()
        assertEquals(24, words.words.size)
        // 🔒 The words stay out of logs.
        assertEquals("RecoveryWords(24 words)", words.toString())
        assertEquals(RecoveryState.SetUp(5), m.recovery().state)
        val again = assertFailsWith<FirlProblem> { m.setUpRecovery() }
        assertEquals(FirlProblem.Kind.RECOVERY_FAILED, again.kind)
        assertEquals("Recovery is already set up on this phone", again.forPeople())
        m.recover(words.words.joinToString(" "))
        assertEquals("recover 24 words", node.calls.last())
        assertEquals(RecoveryState.Recovering(6, needsWords = false), m.recovery().state)
        node.refuse = FirlException.RecoveryFailed("those aren't valid recovery words")
        val typo = assertFailsWith<FirlProblem> { m.recover("abandon") }
        assertEquals("Those words don't add up. Check each one for a typo", typo.forPeople())
        node.refuse = FirlException.RecoveryFailed("recover on a new, empty phone")
        assertTrue("new phone" in assertFailsWith<FirlProblem> { m.recover("abandon") }.forPeople())
    }

    @Test
    fun withoutADirectoryThePhoneStillOpens() {
        val node = FakeNode().apply { refuse = FirlException.CannotStart("no UDP") }
        val m = FirlMessenger(node)
        assertEquals(false, m.recovery().hasDirectory)
        assertEquals(null, FakeNode().also { FirlMessenger(it, directory = null) }.directory, "none asked for")
    }

    @Test
    fun typedWordsAreCheckedByTheCore() {
        val m = FirlMessenger(FakeNode(), checkWords = { CoreWordsCheck(it.split(" ").size.toUInt(), listOf(2u), false) })
        assertEquals(WordsCheck(3, listOf(2), false), m.checkRecoveryWords("a b c"))
    }

    @Test
    fun meetingAgainArrivesAsAChange() = assertEquals<Change>(
        Change.MetAgain(Person("bb", "contact-bb", false)),
        Event.MetAgain(CorePerson("bb", "contact-bb", false)).toChange(),
    )

    @Test
    fun coreEventsArriveAsChanges() = runTest {
        val node = FakeNode()
        val m = FirlMessenger(node)
        val first = async(start = CoroutineStart.UNDISPATCHED) { m.changes.first() }
        node.listener!!.onEvent(Event.ChatChanged("c1"))
        assertEquals(Change.ChatChanged("c1"), first.await())
    }
}
