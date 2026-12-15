// The entry point: wiring (Koin), navigation, and the Rust core for phones.
// Only a `dev` variant exists until the hardware-key one (Phase 3): software
// keys and pasted or scanned codes (ADR 0033, 0036). Its jniLibs come from
// scripts/build-android.sh and aren't committed.
plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.firl.app"
    // Compose 1.13 needs API 37.1 or later to compile against.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    defaultConfig {
        applicationId = "dev.firl"
        minSdk = 28
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0-dev"
    }
    flavorDimensions += "keys"
    productFlavors {
        create("dev") {
            dimension = "keys"
            applicationIdSuffix = ".dev"
            versionNameSuffix = "-dev"
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions { unitTests.all { it.useJUnitPlatform() } }
    packaging { jniLibs { useLegacyPackaging = false } }
}

dependencies {
    implementation(project(":core-bridge"))
    implementation(project(":domain"))
    implementation(project(":platform-api"))
    implementation(project(":platform-android"))
    implementation(project(":designsystem"))
    implementation(project(":feature-onboarding"))
    implementation(project(":feature-meet"))
    implementation(project(":feature-chat"))
    implementation(project(":feature-groups"))
    implementation(project(":feature-contacts"))
    implementation(project(":feature-settings"))
    implementation(project(":feature-recovery"))
    implementation(platform(libs.compose.bom))
    implementation(libs.activity.compose)
    implementation(libs.navigation.compose)
    implementation(libs.koin.android)
    implementation(libs.koin.androidx.compose)
    implementation(libs.coroutines.android)
    implementation(libs.work.runtime)
    // JNA for phones (with its native part); the bindings call the core through it.
    implementation("${libs.jna.get().module}:${libs.jna.get().version}@aar")
    testImplementation(libs.kotlin.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}
