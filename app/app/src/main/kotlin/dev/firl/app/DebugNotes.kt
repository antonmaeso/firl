package dev.firl.app

import android.content.Context
import android.os.Build
import dev.firl.domain.DebugEvent
import dev.firl.domain.DebugLog
import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import java.io.File
import kotlinx.coroutines.CancellationException

/**
 * The debug log's file and first line (ADR 0081): the build and the phone's
 * model and Android version, nothing about its owner. In the app's
 * no-backup folder (backups are off anyway, ADR 0070).
 */
fun debugLogFor(context: Context): DebugLog {
    val info = context.packageManager.getPackageInfo(context.packageName, 0)
    val about = "${context.packageName} ${info.versionName} (${info.longVersionCode}) · " +
        "Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}) · ${Build.MANUFACTURER} ${Build.MODEL}"
    return DebugLog(File(context.noBackupFilesDir, "debug.log"), about)
}

/** The version code, for the start-up line. */
fun versionCode(context: Context): Long = context.packageManager.getPackageInfo(context.packageName, 0).longVersionCode

/**
 * Notes a crash in the debug log (its type and where only), then lets
 * Android handle it as before.
 */
fun noteCrashes(log: DebugLog) {
    val before = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, error ->
        try {
            log.note(DebugEvent.CRASH, error = error)
        } catch (_: Throwable) {
            // The crash itself matters more than its note.
        }
        before?.uncaughtException(thread, error)
    }
}

/** [inner], noting in the debug log whether the phone opened, and if not, the problem's kind; then each look for contacts who moved. */
class NotedOpener(private val inner: PhoneOpener, private val log: DebugLog) : PhoneOpener {
    override val defaultRelay: String? get() = inner.defaultRelay

    override suspend fun open(relayUrl: String?): Messenger = try {
        inner.open(relayUrl).also {
            log.note(DebugEvent.PHONE_OPENED)
            it.noteLooks { step, number -> log.note(DebugEvent.LOOK, count = number, detail = step) }
        }
    } catch (e: CancellationException) {
        throw e
    } catch (e: FirlProblem) {
        log.note(DebugEvent.PHONE_NOT_OPENED, detail = e.kind, error = e)
        throw e
    } catch (e: Exception) {
        log.note(DebugEvent.PHONE_NOT_OPENED, error = e)
        throw e
    }
}
