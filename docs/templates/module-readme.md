# <module name>

> One sentence: what this module is for.

**Consensus-critical:** yes / no
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Why this module exists and the problem it solves.

## Responsibilities
- What it does.

**Not responsible for:**
- What it deliberately leaves to other modules (and which ones).

## Public API
The main types and functions other modules use, with one line each.
(Full details are in the generated rustdoc / KDoc.)

## Commands / events
Commands it handles and events it emits, if any. "None" otherwise.

## Ports
- **Uses:** ports this module calls (e.g. `Store`, `Clock`).
- **Implements:** ports this module provides an adapter for.

## Depends on / used by
- **Depends on:** modules (must match `docs/architecture/dependencies.md`).
- **Used by:** modules that call this one.

## Invariants & security guarantees
Rules this module always enforces, e.g. "rejects any record whose signature
doesn't verify". Each one should have a test (name it).

## Errors
Error types returned and what callers should do about them.

## Testing
- Unit tests: where they are, what they cover.
- Integration / contract / property tests involving this module.
- How to run them (exact command).

## Related flows & ADRs
- Flows: `docs/architecture/flows/...`
- ADRs: `docs/adr/...`
