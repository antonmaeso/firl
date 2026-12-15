# ADR 0053: The 8-round bound on cut-off replay is part of the rules

- **Status:** accepted (the user accepted K7 (b) at the Gate 1 review,
  2026-12-14)
- **Date:** 2026-12-15
- **Consensus-critical:** yes (it documents a rule that already runs; no
  behaviour change)

## Context
ADR 0022: when someone leaves or is removed, their messages the removal
hadn't seen are void, also ones earlier in the order, so the replay repeats
until the set of cut-offs is stable. To always finish, it stops after 8
rounds and keeps every cut-off found so far. K7: in a pathological history
that could cut off more than strictly needed. Nobody has proven that a fixed
point is always reached, and no test counted the rounds runs actually use.
The review's options: (a) prove a fixed point and drop the bound; (b) keep
the bound, documented as part of the rules. The user chose (b) now, (a) as
follow-up.

## Decision
- **The bound is a rule.** `firl_rules::REPLAY_ROUNDS` = 8: a replay that
  hasn't found stable cut-offs after 8 rounds keeps every cut-off it found
  (the union) and stops. Every phone does exactly this, so phones agree
  whether or not a history reaches the bound. Changing the number is a rule
  change (an ADR and the user's approval).
- **Tests watch it.** Each `Group` records the most rounds any of its full
  replays needed (`Group::most_replay_rounds`; 9 means one stopped at the
  bound). The property test (`same_messages_same_state_in_any_order`, 256
  histories in three delivery orders) and every simulator run
  (`firl-prototype` `runs`: 16 seeds in the test suite, 10,000 in
  `scripts/property-runs.sh`) fail if any replay reaches 8 rounds, and the
  simulator prints the most rounds seen and its seed. The most seen so far
  is 2.

Protocol version stays **1**: nothing changes on the wire or in the rules'
results (the user's rule: version 1 until something ships).

## Alternatives considered
- **(a) Prove a fixed point and drop the bound:** the right end state, kept
  as follow-up; it needs an argument that each round's cut-offs only grow
  and are bounded by the removals in the log, which hasn't been written.
- **A larger bound:** costs more time only in histories that never happen in
  tests; 8 already leaves a margin of 6 over anything seen.

## Consequences
- Good: the bound is no longer a hidden implementation detail; a history
  that approaches it fails a test with its seed instead of passing silently.
- Bad / costs: one more counter in `Group`.
- Follow-up work: option (a) (K7 stays open for it).

## Affected modules, flows and docs
- Modules: `firl-rules` (`REPLAY_ROUNDS`, `Group::most_replay_rounds`),
  `firl-prototype` (`RunSummary::replay_rounds`, `runs::most_replay_rounds`).
- Flows: `docs/architecture/flows/group-membership-change.md` (unchanged
  steps).
- Protocol docs: none.
