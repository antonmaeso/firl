// The entry point: wiring (Koin), navigation, and the Rust core for phones.
// Two flavours (ADR 0070): `dev` (software keys, meeting by code, the test
// relay: ADR 0033, 0036) and `hardware`, the release one, built against the
// core without `dev`. Each gets its own bindings and jniLibs, written by
// scripts/build-android.sh and not committed. Release APKs are
// `hardwareRelease`; scripts/check-release-apk.sh checks them for dev parts.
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
        versionName = "0.1.0"
    }
    flavorDimensions += "keys"
    productFlavors {
        create("dev") {
            dimension = "keys"
            applicationIdSuffix = ".dev"
            versionNameSuffix = "-dev"
            manifestPlaceholders["appLabel"] = "firl dev"
        }
        create("hardware") {
            dimension = "keys"
            manifestPlaceholders["appLabel"] = "firl"
        }
    }
    buildTypes {
        getByName("release") {
            // Signed with the debug key until there is a release key (Phase 4,
            // K151), so it can be installed on test phones. Not shrunk yet (K152).
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    // The Kotlin bindings of each flavour's core (ADR 0070): :core-bridge and
    // :domain are built against the release ones, so they can't call dev-only
    // parts; the dev flavour adds them back here.
    val core = rootDir.resolve("../core/target")
    sourceSets {
        getByName("dev") { kotlin.srcDir(core.resolve("kotlin")) }
        getByName("hardware") { kotlin.srcDir(core.resolve("kotlin-release")) }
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
    testImplementation(project(":testing"))
    testRuntimeOnly(libs.junit5.launcher)
}
