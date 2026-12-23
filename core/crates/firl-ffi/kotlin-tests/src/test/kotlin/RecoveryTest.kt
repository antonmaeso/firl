import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FriendKey
import uniffi.firl_ffi.KeyException
import uniffi.firl_ffi.KeyOp
import uniffi.firl_ffi.KeyOpResult
import uniffi.firl_ffi.RecoveryState
import uniffi.firl_ffi.WordsRecoveryState
import uniffi.firl_ffi.checkSecretWords
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/** A directory joined through an address where nothing answers; ready when this returns. */
suspend fun useDirectory(p: Phone) {
    p.node.useDirectory(listOf("127.0.0.1:9"))
    withTimeout(30_000) { while (!p.node.recovery().hasDirectory) delay(50) }
}

/** The owner's chip key as the JVM makes one (HMAC only): it notes what the core asks and answers when told to. */
class JvmOwnerKey : FriendKey {
    private val secret = SecretKeySpec(ByteArray(32) { 7 }, "HmacSHA256")
    private val asked = LinkedBlockingQueue<Pair<String, KeyOp>>()

    override fun createKeys() = Unit

    override fun publicKey(): ByteArray = throw KeyException.Unavailable()

    override fun startOp(requestId: String, op: KeyOp) {
        asked += requestId to op
    }

    /** The person unlocks: the waiting operation is done. */
    fun answer(p: Phone) {
        val (id, op) = assertNotNull(asked.poll(30, TimeUnit.SECONDS), "the core didn't ask the key")
        val input = assertIs<KeyOp.Hmac>(op).input
        val output = Mac.getInstance("HmacSHA256").run {
            init(secret)
            doFinal(input)
        }
        p.node.finishKeyOp(KeyOpResult(id, output, null))
    }
}

/**
 * Recovery with words and friends as the app calls it (ADR 0069), as far as
 * one phone goes. The full path, with friends, is in firl-ffi's
 * tests/recovery_words.rs.
 */
class RecoveryTest {
    /** Words of the list, not a person's. */
    private val words = listOf("abandon", "ability", "able", "about", "above", "absent")

    @Test fun typedWordsAreCheckedOneByOne() {
        val all = checkSecretWords(words, 6u)
        assertEquals(Triple(6u, emptyList<UInt>(), true), Triple(all.wanted, all.unknown, all.complete))
        val typo = checkSecretWords(words.take(5) + "zzz", 6u)
        assertEquals(listOf(6u), typo.unknown)
        assertFalse(typo.complete)
        assertFalse(checkSecretWords(words.take(3), 6u).complete)
    }

    @Test fun aNewPhoneRecoversAndGoesOnAfterARestart() = runBlocking {
        val key = JvmOwnerKey()
        val n = open()
        n.node.attachFriendKey(key)
        assertEquals(WordsRecoveryState.NOT_STARTED, n.node.wordsRecoveryStatus().state)
        val e = assertFailsWith<FirlException.RecoveryFailed> { n.node.startWordsRecovery(words.take(2)) }
        // 🔒 Never the words in an error.
        assertFalse(words.any { it in e.reason })

        n.node.startWordsRecovery(words)
        assertEquals(WordsRecoveryState.COLLECTING, n.node.wordsRecoveryStatus().state)
        assertFailsWith<FirlException.RecoveryFailed> { n.node.startWordsRecovery(words) }
        n.node.saveWordsRecovery()
        key.answer(n)

        // Reopened: it goes on with an unlock, and the words aren't typed again.
        n.node.stop()
        n.node.close()
        val again = open(folder = n.folder)
        again.node.attachFriendKey(key)
        assertEquals(WordsRecoveryState.NOT_STARTED, again.node.wordsRecoveryStatus().state)
        again.node.resumeWordsRecovery()
        key.answer(again)
        val status = again.node.wordsRecoveryStatus()
        assertEquals(WordsRecoveryState.COLLECTING to null, status.state to status.savedProblem)

        // Cancelled: nothing is left to go on with.
        again.node.cancelWordsRecovery()
        assertFailsWith<FirlException.RecoveryFailed> { again.node.resumeWordsRecovery() }
        again.close()
    }

    /** `canRecover` decides if the app offers recovery at the start. */
    @Test fun aPhoneSomeoneKnowsIsNotNewAnyMore() = runBlocking {
        val (a, b) = open() to open()
        val before = a.node.recovery()
        assertEquals(RecoveryState.NotSetUp, before.state)
        assertTrue(before.canRecover)
        assertFalse(before.hasDirectory)
        connect(a, b)
        meet(a, b)
        useDirectory(a)
        assertFalse(a.node.recovery().canRecover)
        a.close()
        b.close()
    }
}
