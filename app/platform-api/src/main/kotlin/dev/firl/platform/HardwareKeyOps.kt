package dev.firl.platform

/**
 * One keyed operation on the phone's second hardware key (ADR 0069). Each use needs
 * a fresh unlock. The adapter chooses the algorithm behind it (ECDH, blind RSA or
 * HMAC); the screens and the core see only these operations.
 */
sealed interface KeyOperation {
    /** The x-coordinate of `k * point` (friend's side), 32 bytes. [point] is a SEC1 P-256 point. */
    class Agree(val point: ByteArray) : KeyOperation

    /** HMAC-SHA-256 of [input] under the owner's key (owner's side). Never sent to a friend. */
    class Hmac(val input: ByteArray) : KeyOperation
}

/** Why an operation gave no output. */
enum class KeyOpError {
    /** The person dismissed the unlock prompt. */
    CANCELLED,

    /** The unlock didn't happen. */
    NEEDS_AUTH,

    /** The key is gone (a reset phone or a changed lock): a new setup is needed. */
    KEY_INVALIDATED,

    /** No key of this kind on this phone. */
    UNAVAILABLE,
}

/** The answer to one [KeyOperation]. */
sealed interface KeyOpAnswer {
    class Done(val output: ByteArray) : KeyOpAnswer

    data class Failed(val error: KeyOpError) : KeyOpAnswer
}

/**
 * Runs one operation behind the phone's unlock prompt. Returns at once. The answer is
 * passed to [onAnswer] once, on the main thread, with the id the operation was started with.
 * Never logs the operation's input or output.
 */
interface HardwareKeyOps {
    fun start(requestId: String, operation: KeyOperation, onAnswer: (requestId: String, answer: KeyOpAnswer) -> Unit)
}
