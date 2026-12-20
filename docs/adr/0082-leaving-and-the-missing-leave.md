# ADR 0082: An unfriend's effect, and the leave a Left phone is missing (K157)

- **Status:** proposed (diagnosis and options; no code changed; needs the user's choice)
- **Date:** 2026-12-20
- **Consensus-critical:** yes

## Context
Seed 2920 of the 10,000 nightly random runs (K157, 🔒) ends with two phones
disagreeing about who is in the group. The replay of the seed (`FIRL_SIM_SEED=2920
scripts/sim-seeded.sh --release --test random_runs replay`) shows the chain:

1. P0 leaves the group (P0 seq 4). P3 and P4 have it; P2 never gets it.
2. P4 unfriends P0 (P4 seq 1). P0 is already Left in P4's order, so ADR 0005's
   rule ("the unfriender leaves groups they share", `take_out` in
   `firl-rules/src/group.rs`) doesn't take P4 out there: `is_active(other)` is
   false. P2 hasn't got P0's leave, so on P2's phone P0 is still active when
   P4 unfriends it, and P4 leaves. Result: P4 is Left on P2's phone and Active
   on P3's and P4's.
3. P2 unfriends P4 (P2 seq 5). On P2's phone P4 is already Left, so the
   condition `is_active(by) && is_active(other)` is false: P2 doesn't leave.
   On P3's and P4's phones P4 is Active, so P2 is taken out there.
4. P2 is Left on P3's and P4's phones. Their sync answers P2 with
   `Response::Denied`, carrying only `exit_proof(P2)`: the signed records about
   P2 and their causal past. P0's leave isn't one of them, so P2 never gets it.
   P2 keeps P0 as a member, and the others don't.

So the same unfriend has a different effect on each phone, because the effect
checks whether the other person is active at the moment, and phones that
haven't seen the same records reach different answers. ADR 0067 fixed the
racing-add case of this (K156); this one is the missing-record case.

## What was tried (scratch, reverted; nothing shipped)
- **Denied carries the whole log:** seed 2920 passes, but it lets a Left
  member read messages posted after it left. Not acceptable.
- **Denied carries the log prefix up to the entry that took the requester
  out:** seed 2920 passes, but 181 of the 10,000 seeds fail (e.g. seed 160:
  "members [P0, P3], but phones that think they're in: [P3]"). The cause isn't
  known yet; probably a record in the prefix changes the requester's own view
  once it's inserted.

## Decision
None yet. The options:

- **A. Catch up to the exit point.** Denied carries the prefix up to the
  requester's exit, so a Left phone learns what it was missing before it left.
  Needs the cause of the 181 failures found first. Changes sync behaviour, so it
  also needs a protocol-version decision (nothing has shipped; see ADR 0021,
  0022, 0027).
- **B. Make the unfriend's effect independent of what each phone has seen.**
  For example: an unfriend takes the unfriender out whenever the other person
  was a member at any point in the order before it, not only at its moment
  (ADR 0005 "shared"). Changes the rules, and must be checked against ADR 0049
  and 0067 (K31, K156).
- **C. Keep K157 as a known issue** and excuse seed 2920 in the runs, as K7 and
  K30 are. Hides a live security issue; the nightly goes green.

Recommended: investigate A's 181 failures first (cheap, keeps the rules); if
that fails, B. Not C without the user's say-so.

## Alternatives considered
- Excuse the seed (C): rejected for now, see above.

## Consequences
- Good: the seed's cause is written down, so the next person doesn't repeat the trace.
- Bad / costs: K157 stays open and the nightly property job stays red until A or B is chosen and built.
- Follow-up work: pick A, B or C; then an accepted ADR, the change, and the property tests.

## Affected modules, flows and docs
- Modules: firl-rules (`take_out`, the unfriend rule, ADR 0005), firl-engine (`sync::respond`, `exit_proof`), firl-prototype (`runs.rs`, the replay).
- Flows: `docs/architecture/flows/` (unfriend, sync-catch-up).
- Protocol docs: a Denied answer's contents, if A is chosen.
