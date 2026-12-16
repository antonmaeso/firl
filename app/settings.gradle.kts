// The firl Android app (fast track B.3: dev variant only). Modules and the
// rules between them: docs/PLAN.md 17.5; checked by :architecture-tests.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "firl"

include(
    ":app",
    ":core-bridge",
    ":domain",
    ":platform-api",
    ":platform-android",
    ":designsystem",
    ":feature-onboarding",
    ":feature-meet",
    ":feature-chat",
    ":feature-groups",
    ":feature-contacts",
    ":feature-settings",
    ":feature-recovery",
    ":testing",
    ":architecture-tests",
)
