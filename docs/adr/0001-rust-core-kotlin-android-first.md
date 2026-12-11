# ADR 0001: Rust core, Kotlin/Compose, Android first

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** no

## Context
One codebase is needed for the security logic on Android and iPhone; the developer knows Kotlin.

## Decision
A shared **Rust core** (UniFFI bindings) with a **Kotlin + Jetpack Compose** Android app first. iPhone later via **Kotlin Multiplatform + Compose Multiplatform**, with SwiftUI as the fallback if the Rust↔Kotlin/Native link (Spike S5) isn't good enough.

## Alternatives considered
- Flutter: one UI but adds Dart.
- React Native / Tauri: extra layers (JS engine / webview) in a security app.

## Consequences
- Security logic written and audited once.
- No `android.*` imports outside `:platform-android`/`:app`, to keep the KMP route open.
- Spike S5 decides the iPhone UI route.

## Affected modules, flows and docs
- all
