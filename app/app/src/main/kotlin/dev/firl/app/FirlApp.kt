package dev.firl.app

import android.app.Application
import org.koin.android.ext.koin.androidContext
import org.koin.core.context.startKoin

/** Starts dependency injection; the phone itself opens on the set-up screen. */
class FirlApp : Application() {
    override fun onCreate() {
        super.onCreate()
        startKoin {
            androidContext(this@FirlApp)
            modules(appModule, variantModule)
        }
    }
}
