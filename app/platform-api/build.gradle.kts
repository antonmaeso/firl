// Interfaces to what only the phone can do (PLAN.md 17.5). No Android
// imports: implementations live in :platform-android.
plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.firl.platform"
    // Compose 1.13 needs API 37.1 or later to compile against.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    defaultConfig { minSdk = 28 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    api(libs.compose.runtime)
    // KeyUnlock.needed is a StateFlow.
    api(libs.coroutines.core)
}
