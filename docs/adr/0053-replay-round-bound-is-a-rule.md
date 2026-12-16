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
  bound). Every simulator run (`firl-prototype` `runs`: 16 seeds in the
  test suite, 10,000 in `scripts/property-runs.sh`) reports it, and the
  summary prints the most rounds seen and its seed; a run that reached the
  bound is listed as known issue K7 (excused, like K16, K30, K34). The
  property test (`same_messages_same_state_in_any_order`) checks that every
  delivery order gives the same outcomes whether or not the bound is
  reached.

## What the counting found: there is not always a fixed point
The review hoped for (a), a proof that the replay always reaches a stable
set of cut-offs. It doesn't. In 500 seeded simulator runs, seed 456 reached
the bound, and the cut-offs alternate between two sets for ever. A
deterministic unit test reproduces it
(`racing_removals_that_undo_each_other_stop_at_the_round_bound_k7`):
a, p and y vote q out, y's vote completing it; a and z vote y out, z's vote
(which hadn't seen y's) completing it only once q is out. With y's vote
applied, q leaves and z's vote removes y, which cuts off y's racing vote;
without y's vote, q stays and z's vote removes nobody, so y's vote counts
again. At the bound, keeping every cut-off found leaves y's vote void while
y stays a member: more is cut off than needed, as K7 says, but every phone
agrees. Other runs need at most 2 rounds.

Protocol version stays **1**: nothing changes on the wire or in the rules'
results (the user's rule: version 1 until something ships).

## Alternatives considered
- **(a) Prove a fixed point and drop the bound:** impossible as the rules
  stand, since the example above has none. A different rule for such
  cycles (for example: a cut-off whose own removal is undone by it doesn't
  count, or racing removals are settled one at a time in the order) would
  be a rule change for the user to decide.
- **A larger bound:** costs more time only in histories that never happen in
  tests; 8 already leaves a margin of 6 over anything seen.

## Consequences
- Good: the bound is no longer a hidden implementation detail; runs that
  reach it are counted and named by seed.
- Bad / costs: one more counter in `Group`; in histories like the one above
  a member's racing message stays void although they remain a member.
- Follow-up work: K7 stays open: decide whether cycles of cut-offs need a
  rule of their own (above); until then the bound decides, the same on
  every phone.

## Affected modules, flows and docs
- Modules: `firl-rules` (`REPLAY_ROUNDS`, `Group::most_replay_rounds`),
  `firl-prototype` (`RunSummary::replay_rounds`, `runs::most_replay_rounds`).
- Flows: `docs/architecture/flows/group-membership-change.md` (unchanged
  steps).
- Protocol docs: none.
