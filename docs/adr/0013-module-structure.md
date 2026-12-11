# ADR 0013: Highly modular structure (ports and adapters, sans-IO)

- **Status:** accepted
- **Date:** 2026-12-11
- **Consensus-critical:** no

## Context
The user wants a highly modular system.

## Decision
Ports and adapters with a sans-IO engine. Start with the crate set in PLAN 17.3 (merged where small), keeping internal module boundaries so crates can be split later. Boundaries in `docs/architecture/allowed-deps.json`, enforced by `scripts/check-deps.py`.

## Alternatives considered
- One big crate: no enforced boundaries.
- Very fine-grained crates from day one: slow builds early.

## Consequences
- Changing a boundary means editing allowed-deps.json and an ADR.

## Affected modules, flows and docs
- all crates
