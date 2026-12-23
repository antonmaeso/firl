package dev.firl.domain

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Opens this phone's data. The app provides it (dev only for now: software keys). */
fun interface PhoneOpener {
    /** The relay to use unless the person chose one; null if they must choose. */
    val defaultRelay: String? get() = null

    /** Opens or creates the phone, reaching others through [relayUrl] (or only directly). */
    suspend fun open(relayUrl: String?): Messenger
}

/**
 * The phone, once opened. Opened once per app run. [profile] is the owner's
 * name and photo as the app keeps them: the phone gets them when it opens
 * and after each [profileChanged], to send at meetings (ADR 0065).
 */
class PhoneSession(private val profile: () -> OwnProfile, private val opener: PhoneOpener) {
    /** A session whose phone sends no name or photo. */
    constructor(opener: PhoneOpener) : this({ OwnProfile() }, opener)

    private val lock = Mutex()
    private val current = MutableStateFlow<Messenger?>(null)

    /** The open phone, or null before [open]. */
    val messenger: StateFlow<Messenger?> = current.asStateFlow()

    /** The relay to use unless the person chose one; null if they must choose. */
    val defaultRelay: String? get() = opener.defaultRelay

    /** The relay to open with, given the one the person [chose] (blank or null: none). */
    fun relayFor(chose: String?): String? = chose?.trim()?.ifEmpty { null } ?: defaultRelay

    /** Opens the phone, unless it's open already. */
    suspend fun open(relayUrl: String?): Messenger = lock.withLock {
        current.value ?: opener.open(relayUrl).also {
            current.value = it
            sendProfile(it)
        }
    }

    /** The owner changed their name or photo: meetings from now on send the new ones. */
    fun profileChanged() {
        current.value?.let(::sendProfile)
    }

    // A photo the core refuses is left out: the name still goes.
    private fun sendProfile(phone: Messenger) {
        val own = profile()
        runCatching { phone.setProfile(own.name, own.photo) }
            .onFailure { runCatching { phone.setProfile(own.name, null) } }
    }

    /** The open phone; only screens after set-up ask. */
    fun require(): Messenger = checkNotNull(current.value) { "the phone isn't open yet" }
}

/** A short text for a person to read. */
fun Throwable.forPeople(): String = when (this) {
    is FirlProblem -> when (kind) {
        FirlProblem.Kind.CANNOT_START -> "Couldn't start: $reason"
        FirlProblem.Kind.NOT_FOUND -> "Not found"
        FirlProblem.Kind.NOT_ALLOWED -> "Not allowed: $reason"
        FirlProblem.Kind.OUT_OF_REACH -> "$reason's phone can't be reached right now. Try again when it's online"
        FirlProblem.Kind.MEETING_FAILED -> "Meeting failed: $reason"
        FirlProblem.Kind.CATCHING_UP -> "Catching up, try again in a moment"
        FirlProblem.Kind.RECOVERY_FAILED -> recoveryProblem(reason)
        FirlProblem.Kind.UNLOCK_NEEDED -> "Unlock the phone, then try again"
        FirlProblem.Kind.FAILED -> "Something went wrong: $reason"
    }
    else -> "Something went wrong: ${message ?: javaClass.simpleName}"
}

/** Why [url] can't be a relay, for a person to read; null if it can. */
fun relayProblem(url: String): String? =
    if (url.startsWith("http://") || url.startsWith("https://")) null else "The relay starts with http:// or https://"

/** What a person reads when recovery failed for [reason] (the core's, in English). */
private fun recoveryProblem(reason: String): String = when {
    "already has contacts" in reason ->
        "This phone already has people or chats. Recover on a new phone, or clear firl's data in the phone's settings first"
    "new, empty phone" in reason -> "This phone already has its own friends or chats: recover on a new phone"
    "already set up" in reason -> "Recovery is already set up on this phone"
    "directory" in reason -> "Recovery can't start: no connection to the directory. Try again later"
    else -> "Recovery failed: $reason"
}
