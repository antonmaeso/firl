package dev.firl.platform

/**
 * The storage key (32 random bytes) the core makes the database, pickle and
 * network keys from (ADR 0060, K26). Kept on the phone only wrapped by a
 * hardware AES key, which never leaves the keystore; never backed up.
 */
fun interface DbKeyProvider {
    /** The storage key, made on first use. */
    fun storageKey(): ByteArray
}
