# ADR 0004: End-to-end encryption with vodozemac (Olm + Megolm)

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
End-to-end encryption without a central server that orders group changes.

## Decision
**vodozemac**: Olm pairwise sessions set up at meetings; one Megolm sending session per member per group, shared over Olm. Sessions rotate after **100 messages or 7 days**, and **always** on membership changes, unfriends and revocations.

## Alternatives considered
- MLS: needs agreed ordering of group changes, hard P2P; revisit later.

## Consequences
- Weaker post-compromise security than MLS, mitigated by frequent rotation.

## Affected modules, flows and docs
- firl-engine (sessions), flows/send-message.md, flows/session-rotation.md
