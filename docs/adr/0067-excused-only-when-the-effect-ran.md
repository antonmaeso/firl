# ADR 0067: A revocation's own turn is skipped only if its effect took someone out

- **Status:** accepted (the user asked to fix the failing property runs, 2026-12-16)
- **Date:** 2026-12-16
- **Consensus-critical:** yes

## Context
ADR 0049 (K31): when an action was final for a concurrent revocation, the
revocation's effect runs right after that action (the unfriender / the child
leaves), and its own turn is then applied without running the effect again.

The nightly 10,000 random runs found two seeds (2790, 7185) where both people
stayed in the group although the unfriend was applied (K156). The racing
action was someone else's `Add`, placed by the entry ids **before** the add of
the unfriender. At that action the unfriender wasn't a member yet, so the
effect took nobody out; yet the revocation was marked as done, and its own
turn skipped the effect. So the unfriender never left.

## Decision
A revocation counts as "its effect already ran" (`State::excused`) only if
running it at the final action changed the membership. Otherwise its own
turn runs it as before ADR 0049: if both are active members then, the
unfriender (or the child) leaves.

Protocol version stays as it is: nothing has shipped (as in ADR 0021, 0022,
0027, 0049).

## Alternatives considered
- **Run the effect at every later action the revocation is excused at:**
  more work in the replay, and still needs the same check at its own turn.
- **Undo ADR 0049:** brings back K31 (the same unfriend applied or void
  depending on hashes).

## Consequences
- Good: an unfriend always separates the two people if both are ever active
  members together after it; the seeds that failed for this reason pass
  again (seed 2920 fails for another one, K157).
- Bad / costs: one membership comparison per excused revocation.
- Follow-up work: none.

## Affected modules, flows and docs
- Modules: `firl-rules` (`apply_excused`).
- Flows: `docs/architecture/flows/group-membership-change.md` (unchanged
  steps; the effect still happens once).
- Protocol docs: none (no record or encoding change).
