# ADR 0008: Recovery: recovery QR or 3-of-5 friends; parent for a child; fresh start

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Lost phones must not mean lost identity, without weakening security.

## Decision
Recovery by **printed recovery QR/24 words**, or **3 of 5 chosen friends in person** (48 h waiting period, cancellable by the old key). **One parent alone** for a supervised child. Recovers identity, contacts, groups and guardian links. **Old messages are not recovered (fresh start).** A `MovedNotice` is published under the recovery public key so contacts can find the new phone.

## Alternatives considered
- Message history re-shared by friends: rejected for privacy.

## Consequences
- Users must keep the recovery QR safe.

## Affected modules, flows and docs
- firl-engine (recovery), firl-protocol, flows/recovery-qr.md, flows/recovery-social.md
