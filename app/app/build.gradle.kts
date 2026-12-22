// The entry point: wiring (Koin), navigation, and the Rust core for phones.
// Two flavours (ADR 0070): `dev` (software keys, meeting by code, the test
// relay: ADR 0033, 0036) and `hardware`, the release one, built against the
// core without `dev`. Each gets its own bindings and jniLibs, written by
// scripts/build-android.sh and not committed. Release APKs are
// `hardwareRelease`; scripts/check-release-apk.sh checks them for dev parts.
//
// A build for friends (docs/running.md §5) sets, in the environment:
//  FIRL_RELEASE_KEYSTORE, FIRL_RELEASE_STORE_PASSWORD, FIRL_RELEASE_KEY_ALIAS,
//  FIRL_RELEASE_KEY_PASSWORD  the release key (K151), never in the repository;
//  FIRL_REQUIRE_RELEASE_KEY=1  fail rather than sign with the debug key;
//  FIRL_DEFAULT_RELAY          the relay a new phone starts on (https://…);
//  FIRL_VERSION_CODE, FIRL_VERSION_NAME  so a new APK installs over the last.
// Without them a release APK is signed with the debug key, as before.
plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

fun env(name: String): String? = providers.environmentVariable(name).orNull?.takeIf { it.isNotBlank() }

val releaseKeystore = env("FIRL_RELEASE_KEYSTORE")
if (releaseKeystore == null && env("FIRL_REQUIRE_RELEASE_KEY") == "1") {
    throw GradleException("FIRL_REQUIRE_RELEASE_KEY=1 but FIRL_RELEASE_KEYSTORE isn't set: no release key to sign with")
}
val defaultRelay = env("FIRL_DEFAULT_RELAY")
if (defaultRelay != null && !Regex("^https://[A-Za-z0-9.-]+(:[0-9]+)?/?$").matches(defaultRelay)) {
    throw GradleException("FIRL_DEFAULT_RELAY must be https://<host>[:port], like https://firl.example.org")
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
        versionCode = env("FIRL_VERSION_CODE")?.toInt() ?: 1
        versionName = env("FIRL_VERSION_NAME") ?: "0.1.0"
    }
    buildFeatures { buildConfig = true }
    signingConfigs {
        // Debug builds (dev test phones) sign with one stable key from a CI secret, so each new build
        // installs over the last. Without the secret, the default debug key is used. Never the release key.
        val devKeystore = env("FIRL_DEV_KEYSTORE")
        if (devKeystore != null) {
            create("devDebug") {
                storeFile = file(devKeystore)
                storePassword = env("FIRL_DEV_KEYSTORE_PASSWORD") ?: throw GradleException("FIRL_DEV_KEYSTORE_PASSWORD isn't set")
                keyAlias = env("FIRL_DEV_KEY_ALIAS") ?: "firl-dev"
                keyPassword = env("FIRL_DEV_KEYSTORE_PASSWORD") ?: throw GradleException("FIRL_DEV_KEYSTORE_PASSWORD isn't set")
            }
        }
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = env("FIRL_RELEASE_STORE_PASSWORD") ?: throw GradleException("FIRL_RELEASE_STORE_PASSWORD isn't set")
                keyAlias = env("FIRL_RELEASE_KEY_ALIAS") ?: throw GradleException("FIRL_RELEASE_KEY_ALIAS isn't set")
                keyPassword = env("FIRL_RELEASE_KEY_PASSWORD") ?: throw GradleException("FIRL_RELEASE_KEY_PASSWORD isn't set")
            }
        }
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
            // The relay a new phone starts on; null = none (the person types one).
            buildConfigField("String", "DEFAULT_RELAY", defaultRelay?.let { "\"${it.trimEnd('/')}\"" } ?: "null")
        }
    }
    buildTypes {
        getByName("debug") {
            signingConfig = signingConfigs.findByName("devDebug") ?: signingConfigs.getByName("debug")
        }
        getByName("release") {
            // The release key when one is given (a build for friends), else the
            // debug key, so CI's release APK installs on test phones (K151).
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            // Shrunk with R8, names kept (K152; proguard-rules.pro).
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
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
    // The QR scanner and its camera screen: dev builds only (ADR 0068 point 12).
    "devImplementation"(libs.zxing.embedded)
    // JNA for phones (with its native part); the bindings call the core through it.
    implementation("${libs.jna.get().module}:${libs.jna.get().version}@aar")
    testImplementation(libs.kotlin.test)
    testImplementation(libs.junit5)
    testImplementation(project(":testing"))
    testRuntimeOnly(libs.junit5.launcher)
}
