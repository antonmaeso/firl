# ADR 0002: Hardware-backed P-256 keys; refuse phones without a hardware keystore

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Keys must not be stealable. The Secure Enclave supports only P-256; hardware keystores on Android support P-256.

## Decision
Identity keys are **P-256, created inside the Secure Enclave / StrongBox / TEE**, non-exportable, biometric-gated with a short reuse window. **Phones without a hardware-backed keystore refuse to run** (release builds). Dev builds may use a software signer.

## Alternatives considered
- Ed25519 in software (prototype): copyable.
- Run with a warning on weak phones: weaker guarantees for everyone they talk to.

## Consequences
- The prototype must move from Ed25519 to P-256 (Phase 1).
- Some older/cheap phones can't use the app.

## Affected modules, flows and docs
- firl-crypto, firl-protocol, firl-ports (DeviceSigner), :platform-android
