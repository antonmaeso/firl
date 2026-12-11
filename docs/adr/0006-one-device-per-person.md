# ADR 0006: One device per person

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Identity = a hardware key on one phone.

## Decision
**One device per person.** A new phone is a key rotation (recovery). No linked tablets/desktops.

## Alternatives considered
- Multi-device: much more complex key management.

## Consequences
- A home-node relay idea needs an exception later (v2).

## Affected modules, flows and docs
- firl-protocol, firl-rules
