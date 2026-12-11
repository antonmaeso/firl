# ADR 0018: Version-vector sync asking the first responder

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** yes

## Context
Catching up after being offline, without a server.

## Decision
Per-author numbering + **version vectors**. Ping all reachable members; for each gap, ask the **first responder that has it**; revocations first; fail over to the next responder.

## Alternatives considered
- Compare only 'latest message': misses gaps.
- Timestamps: clocks are unreliable.

## Consequences
- Planner is sans-IO and already tested in the prototype.

## Affected modules, flows and docs
- firl-engine (sync), flows/sync-catch-up.md
