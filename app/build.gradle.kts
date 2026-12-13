// Plugin versions for every module; each module applies what it needs.
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.jvm) apply false
    alias(libs.plugins.kotlin.compose) apply false
}

// `./gradlew konsistTest` runs only the architecture rules (CLAUDE.md step 5).
tasks.register("konsistTest") {
    group = "verification"
    description = "Checks the module rules of docs/PLAN.md 17.5 and 17.6."
    dependsOn(":architecture-tests:test")
}
