# ADR 0066: Dev builds can lower how many friends must vouch

- **Status:** accepted (the user asked for it twice, 2026-12-16, after hearing
  that it puts a consensus rule behind a build flag)
- **Date:** 2026-12-17
- **Consensus-critical:** yes (dev builds only)

## Context
Three Amigos recovery (ADR 0063) needs a majority of the chosen friends, at
least 3, to vouch in person. Trying it needs three friends' phones, or
terminal phones on a computer (`scripts/three-amigos.sh --phone`). The user
wants to try it with one or two phones, set in the app.

CLAUDE.md says consensus behaviour is never put behind a feature flag. This
ADR records the user's decision to do so for dev builds only; CLAUDE.md
itself is left for the user to update.

## Decision
With the Rust feature `firl-protocol/dev` (turned on by `firl-node/dev`, so
only in dev builds), `records::dev_vouches::set(n)` makes `n` (1 or 2) both
the fewest friends that can be chosen and how many must vouch; any other
value goes back to the rules. It is process-wide, off at start, and set:
- in the app: You → Dev build → "Friends needed to vouch" (3 → 2 → 1),
  kept in the app's preferences and set again at each start;
- in the terminal: `needed <n>`; `scripts/maestro-peer.py`: `/needed?n=`.

Every phone in a test must use the same number: a phone left at 3 refuses
the move (in groups and as a contact). The 48-hour wait never changes.

Release builds never contain it: `firl-ffi` without `dev` has no
`set_vouches_needed`, and `scripts/check-test-codes.sh` and
`scripts/check-release-apk.sh` fail if the release library has it.

## Alternatives considered
- **Terminal phones as the other friends** (no rule change): kept, and the
  default; the user wanted the setting in the app as well.
- **A per-group or per-certificate number:** would change records and the
  protocol for a testing need.

## Consequences
- Good: Three Amigos can be tried with one phone and one friend
  (`e2e/one-phone/three-amigos-one-friend.yaml`).
- Bad / costs: dev phones with different settings disagree about a move;
  dev builds are already not for real use (software keys, pasted codes).
- Follow-up work: the user may want CLAUDE.md's dev-only list to name it.

## Affected modules, flows and docs
- Modules: `firl-protocol` (`dev_vouches`, `min_recovery_friends`), `firl-node`,
  `firl-ffi`, `firl-cli`, `:domain` (`DevClock`), `:feature-settings`,
  `:feature-recovery`, `:app` (dev variant).
- Flows: `docs/architecture/flows/recovery-social.md`.
- Protocol docs: none (no record or encoding change).
