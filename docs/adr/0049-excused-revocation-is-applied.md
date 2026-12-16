# ADR 0049: A revocation whose effect ran at a final action is applied itself

- **Status:** accepted (the user accepted K31 (b) at the Gate 1 review,
  2026-12-14)
- **Date:** 2026-12-15
- **Consensus-critical:** yes

## Context
ADR 0022: when an `Add` was already final for a concurrent revocation (an
unfriend, or a parent's approval revocation), the add stands and the
revocation's effect runs right after it (the unfriender / the child leaves).
K31: the revocation message itself still had its own turn in the order. If
the entry ids put it after the add, its author had already left by that very
effect, so the message was void (`Removed`); before the add, it was applied.
Same membership either way, but the outcome of the same message depended on
hashes, which is hard to explain to people ("your unfriend was void, yet it
worked").

## Decision
The replay remembers each revocation whose effect it ran at a final action
(`State::excused`). When that revocation's own turn comes, it is **applied**
without running its effect again, whatever its author's standing by then.
Checks that come first still apply: a cut-off from another removal, a bad
embedded record, or a message before the group's `Create` stays void.

Only the outcome of that one message changes (void → applied); membership,
cut-offs and every other message's outcome are unchanged, so the
membership the property tests check is the same as before.

Protocol version stays **1**: nothing has shipped (the user's rule, as in
ADR 0021, 0022, 0027).

## Alternatives considered
- **(a) Leave it** (same membership either way): the review recommended (b)
  if cheap, and it is a set and one check.
- **Run the effect only at the revocation's own turn:** a revocation sorted
  before the add would then have no effect at all (ADR 0022 explains why the
  effect runs at the add).

## Consequences
- Good: one answer for "what did my unfriend do" on every phone and for every
  entry id; incremental application and a full replay agree on the new set
  (`matches_full_replay` compares it).
- Bad / costs: one more set in the replay state.
- Follow-up work: none.

## Affected modules, flows and docs
- Modules: `firl-rules` (`State::excused`, `apply_excused`, `apply`).
- Flows: `docs/architecture/flows/group-membership-change.md`
- Protocol docs: none (no record or encoding change).
