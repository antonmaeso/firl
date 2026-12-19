package dev.firl.app

import android.app.Application
import dev.firl.domain.Announcer
import dev.firl.domain.DebugEvent
import dev.firl.domain.DebugLog
import dev.firl.domain.PhoneSession
import dev.firl.platform.Notifier
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import org.koin.android.ext.koin.androidContext
import org.koin.core.context.startKoin

/** Starts screen protection, dependency injection and notifications; the phone itself opens on the set-up screen, or in [CatchUp]. */
class FirlApp : Application() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onCreate() {
        super.onCreate()
        // Before any activity: release builds block screenshots on every screen.
        SecureScreens.install(this)
        val koin = startKoin {
            androidContext(this@FirlApp)
            modules(appModule, variantModule)
        }.koin
        val log = koin.get<DebugLog>()
        noteCrashes(log)
        log.note(DebugEvent.APP_STARTED, count = versionCode(this))
        val notifier = koin.get<Notifier>()
        scope.launch { koin.get<Announcer>().tell { notifier.show(it.chatId, it.title, it.text) } }
        // Only once there is a phone: before that there is nothing to catch up with.
        scope.launch {
            koin.get<PhoneSession>().messenger.filterNotNull().first()
            CatchUp.schedule(this@FirlApp)
        }
    }
}
