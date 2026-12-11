# ADR 0003: Key attestation required in release builds

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
A modified app could skip rules; a software key could be copied.

## Decision
Key attestation (Android Key Attestation, Apple App Attest) is **exchanged and verified at every meeting** and **required in release builds**. Off in dev builds so emulators work; CI checks release builds have it on.

## Alternatives considered
- Badge only: users would ignore it.
- No attestation: hacked clients easier.

## Consequences
- Emulators can't meet in release builds.
- Attestation roots/revocation lists must be kept current.

## Affected modules, flows and docs
- firl-engine (handshake), :platform-android, flows/meeting.md
