package dev.firl.app

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import dev.firl.domain.PhoneSession
import dev.firl.platform.Settings
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeoutOrNull
import org.koin.core.component.KoinComponent
import org.koin.core.component.inject

/**
 * Opens the phone for a moment and lets the core catch up with everyone in
 * reach (ADR 0041). What arrives becomes notifications, as always.
 */
class CatchUp(context: Context, params: WorkerParameters) : CoroutineWorker(context, params), KoinComponent {
    private val session: PhoneSession by inject()
    private val settings: Settings by inject()

    override suspend fun doWork(): Result {
        try {
            val phone = session.open(session.relayFor(settings.relayUrl))
            // Opening it just now asks everyone too, but this process may
            // have been asleep with the phone open: then nobody was asked.
            withTimeoutOrNull(AT_MOST) { phone.catchUp() }
            delay(FOR_THE_REST)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // Set-up says why once the person opens the app; the next turn tries again.
        }
        return Result.success()
    }

    companion object {
        private val AT_MOST = 60.seconds

        /** For keys still on their way, and for others to fetch from here. */
        private val FOR_THE_REST = 15.seconds

        /** The shortest time between two turns Android allows. */
        private const val MINUTES = 15L

        /** From now on, also after the phone restarts. Asking again changes nothing. */
        fun schedule(context: Context) {
            val online = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()
            val work = PeriodicWorkRequestBuilder<CatchUp>(MINUTES, TimeUnit.MINUTES)
                .setConstraints(online)
                .setInitialDelay(MINUTES, TimeUnit.MINUTES)
                .build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork("catch-up", ExistingPeriodicWorkPolicy.KEEP, work)
        }
    }
}
