package dev.firl.platform.android

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import dev.firl.platform.DbKeyProvider
import dev.firl.platform.UnsupportedPhoneException
import java.io.File
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.ProviderException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The storage key (K26, ADR 0060): 32 random bytes, kept in the app's
 * no-backup files only wrapped (AES-256-GCM) by a hardware AES key in the
 * keystore (StrongBox if present, else the TEE). The AES key needs no
 * unlock, so the phone can catch up in the background; it never leaves the
 * keystore, so the file is useless on any other phone. A key the keystore
 * keeps in software is refused unless [KeyPolicy.allowSoftware].
 */
class KeystoreDbKey(private val context: Context, private val policy: KeyPolicy) : DbKeyProvider {
    private val file: File get() = File(context.noBackupFilesDir, FILE)

    @Synchronized
    override fun storageKey(): ByteArray {
        val aes = aesKey()
        val kept = file
        if (kept.exists()) {
            val wrapped = WrappedKey.decode(kept.readBytes())
            return cipher(Cipher.DECRYPT_MODE, aes, wrapped.iv).doFinal(wrapped.sealed)
        }
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val c = cipher(Cipher.ENCRYPT_MODE, aes, null)
        val wrapped = WrappedKey(c.iv, c.doFinal(key))
        val tmp = File(kept.parentFile, "$FILE.new")
        tmp.writeBytes(wrapped.encode())
        check(tmp.renameTo(kept)) { "couldn't keep the storage key" }
        return key
    }

    private fun cipher(mode: Int, key: SecretKey, iv: ByteArray?): Cipher =
        Cipher.getInstance("AES/GCM/NoPadding").apply {
            if (iv == null) init(mode, key) else init(mode, key, GCMParameterSpec(128, iv))
            updateAAD(WrappedKey.LABEL)
        }

    private fun aesKey(): SecretKey {
        val store = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        if (!store.containsAlias(ALIAS)) {
            check(!file.exists()) { "the storage key's hardware key is gone: the phone's data can't be opened" }
            make()
        }
        val key = store.getKey(ALIAS, null) as SecretKey
        try {
            policy.check(levelOf(key))
        } catch (e: UnsupportedPhoneException) {
            store.deleteEntry(ALIAS)
            throw e
        }
        return key
    }

    private fun make() {
        fun spec(strongBox: Boolean) =
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .apply { if (strongBox) setIsStrongBoxBacked(true) }
                .build()
        val tries = if (hasStrongBox(context)) listOf(true, false) else listOf(false)
        var last: Exception? = null
        for (strongBox in tries) {
            try {
                KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE).run {
                    init(spec(strongBox))
                    generateKey()
                }
                return
            } catch (e: ProviderException) {
                last = e
            } catch (e: GeneralSecurityException) {
                last = e
            }
        }
        throw UnsupportedPhoneException("This phone couldn't make a hardware key: ${last?.javaClass?.simpleName}")
    }

    companion object {
        /** The wrapping key's name in the keystore. */
        const val ALIAS = "firl.storage.1"

        /** The wrapped storage key, in the no-backup files. */
        const val FILE = "storage.key"
    }
}
