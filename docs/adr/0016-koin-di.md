# ADR 0016: Koin for dependency injection

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** no

## Context
Dependency injection for the Kotlin app that also works with Kotlin Multiplatform.

## Decision
**Koin.**

## Alternatives considered
- Hilt: Android-only.
- Manual DI: fine but more wiring code.

## Consequences
- Works for the KMP route.

## Affected modules, flows and docs
- :app
