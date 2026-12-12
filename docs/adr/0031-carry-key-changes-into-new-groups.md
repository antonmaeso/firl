# ADR 0031: Create and Add carry members' earlier key changes

- **Status:** accepted (the user chose this option for K15, 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes (record format and group rules)

## Context
Known issue K15. After a recovery (ADR 0008, ADR 0023) a person's MetCerts,
approvals and guardian links are all with their old key. Groups that existed
before the move learn it from a `KeyChange` message, and from then on
records made with the old key count for the new one. A group created after
the move never sees that message, so its `Create` (or a later `Add` of that
person) fails the all-pairs rule with `HaveNotMet` unless everyone meets the
person again.

## Decision
- `Body::Create` and `Body::Add` gain `moves: Vec<CarriedMove>`, where
  `CarriedMove { rotation: KeyRotation, old_cert: Option<RecoveryCert> }`.
- A carried move counts only if it **proves itself without the group**
  (checked once when the entry is stored; invalid ones are dropped, like
  invalid certs):
  - the rotation's own signatures are valid and it isn't dated after the
    message carrying it (ADR 0027);
  - its authority is the old key itself (`Device`, rank 0), or the recovery
    key named by `old_cert`, the old key's own valid recovery cert (rank 2).
  - Friends-signed and parent moves can't be carried: they depend on the
    group's view (48-hour wait and cancels, guardian links).
- It applies only if its old key is new to the group (not a member, not
  moved here before), it is the first carried move of that key, and its
  chain of moves ends at someone this `Create`/`Add` admits.
- The policies are checked with those moves added, so records made with the
  old key count for the new key. Once the entry takes effect, each old key
  is `Moved` in the group with the move's rank (so a weaker change of it,
  e.g. a thief's `Device` move, can't overrule it later), and the old key's
  recovery cert is registered.
- The protocol version stays 1 (nothing has shipped).

## Alternatives considered
- **Re-meet only**: no rule change, but everyone who recovers must meet
  every member of every new group again.
- **Post the move as a separate `KeyChange` right after `Create`**: the
  `Create` itself would already be void, so the move has to come with it.

## Consequences
- Good: recovery stays painless: new groups and adds work with the MetCerts
  a person already has.
- Bad / costs: `Create`/`Add` encodings change (every entry id changes,
  which reorders concurrent messages in tests; see K31). A `Device` move
  carried by someone holding a stolen old phone gives no more power than the
  old key itself already has.
- Follow-up work: carry multi-step chains (a person who recovered twice);
  the simulator keeps only the latest move.

## Affected modules, flows and docs
- Modules: `firl-protocol` (`CarriedMove`, `Body::Create`/`Add`),
  `firl-rules` (checking and applying carried moves), `firl-prototype`
  (`Proofs::moves`, `Phone::own_moves`, saved)
- Flows: `docs/architecture/flows/recovery-qr.md`
- Protocol docs: `docs/protocol/records.md`
