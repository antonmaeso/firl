import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.RecoveryState
import uniffi.firl_ffi.checkRecoveryWords
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertTrue

/**
 * Roadmap 3.2: recovery as the app calls it. No DHT here: the directory
 * joins through an address where nothing answers, so a recovery begins but
 * nobody finds it (the full path is in firl-ffi's tests/recovery.rs).
 */
/** A directory joined through an address where nothing answers; ready when this returns. */
suspend fun useDirectory(p: Phone) {
    p.node.useDirectory(listOf("127.0.0.1:9"))
    withTimeout(30_000) { while (!p.node.recovery().hasDirectory) delay(50) }
}

class RecoveryTest {
    @Test fun wordsAreMadeAndChecked() = runBlocking {
        val a = open()
        val before = a.node.recovery()
        assertEquals(RecoveryState.NotSetUp, before.state)
        assertTrue(before.canRecover)
        assertFalse(before.hasDirectory)
        assertEquals(24, a.node.setUpRecovery().size)
        assertIs<RecoveryState.SetUp>(a.node.recovery().state)
        // Nobody has them yet, so new ones can replace them.
        val words = a.node.setUpRecovery()

        val all = checkRecoveryWords(words.joinToString("  ").uppercase())
        assertEquals(Triple(24u, emptyList<UInt>(), true), Triple(all.count, all.unknown, all.valid))
        val typo = checkRecoveryWords((words.take(23) + "zzz").joinToString(" "))
        assertEquals(listOf(24u), typo.unknown)
        assertFalse(typo.valid)
        assertFalse(checkRecoveryWords(words.take(12).joinToString(" ")).valid)
        a.close()
    }

    @Test fun aNewPhoneRecoversOnlyWithValidWordsAndADirectory() = runBlocking {
        val old = open()
        val words = old.node.setUpRecovery().joinToString(" ")
        old.close()

        val n = open()
        assertFailsWith<FirlException.RecoveryFailed> { n.node.recover(words) }
        useDirectory(n)
        val e = assertFailsWith<FirlException.RecoveryFailed> { n.node.recover("abandon ability able") }
        // 🔒 Never the words in an error.
        assertFalse("abandon" in e.reason)
        n.node.recover(words)
        val state = assertIs<RecoveryState.Recovering>(n.node.recovery().state)
        assertFalse(state.needsWords)

        // Reopened: the words aren't kept, so they're needed again; typing
        // them again resumes.
        n.node.stop()
        n.node.close()
        val again = open(folder = n.folder)
        useDirectory(again)
        assertEquals(true, (again.node.recovery().state as RecoveryState.Recovering).needsWords)
        again.node.recover(words)
        assertEquals(false, (again.node.recovery().state as RecoveryState.Recovering).needsWords)
        again.close()
    }

    @Test fun aPhoneSomeoneKnowsCantRecover() = runBlocking {
        val (a, b) = open() to open()
        connect(a, b)
        meet(a, b)
        useDirectory(a)
        assertFalse(a.node.recovery().canRecover)
        val words = b.node.setUpRecovery().joinToString(" ")
        assertFailsWith<FirlException.RecoveryFailed> { a.node.recover(words) }
        // b met a, so b's words can't be replaced any more.
        assertFailsWith<FirlException.RecoveryFailed> { b.node.setUpRecovery() }
        a.close()
        b.close()
    }
}
