# ADR 0015: Event-sourced core with commands, events and queries

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
State must be auditable, replayable and identical across phones.

## Decision
The ordered log of signed records is the source of truth; all state is derived from it. Apps use **commands in, events out, plus query models**.

## Alternatives considered
- Mutable state tables as the truth: hard to replay and compare.

## Consequences
- Log grows; compaction designed later.
- Simulator can replay any history.

## Affected modules, flows and docs
- firl-rules, firl-engine, firl-node
