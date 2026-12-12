# ADR 0026: Apply a message on top of the group state when it had seen everything

- **Status:** accepted (2026-12-12; approach agreed with the user for K3)
- **Date:** 2026-12-12
- **Consensus-critical:** yes (how `firl-rules` computes the state; the
  state itself is unchanged, so no protocol version bump)

## Context
ADR 0022 computes a group's state by replaying the whole log from scratch on
every stored message, so a group's life costs O(n²) (K3). Most messages
arrive in order: the author had seen everything the receiving phone holds.
Any shortcut must give exactly the state a full replay gives, on every phone,
or phones disagree.

## Decision
When a stored message `m` had seen every other stored message (its causal
clock covers the log), `insert` applies it on top of the current state in
one step instead of replaying. This is exact because:
- `m` is last in the deterministic order and nothing is concurrent with it,
  so the order and every earlier clock are unchanged;
- a revocation in `m` can't count against earlier actions (it saw them), and
  a cut-off by `m` can't void earlier messages (it saw them);
- `m` as an author's first acknowledgement of an earlier action can't make
  that action final against any revocation (it saw the revocation too);
- the replay's other whole-log inputs are left alone: a message carrying a
  guardian link or a `Cancel` of a key change always replays;
- cut-offs: earlier messages behave as before in every round, and the new
  messages' own cut-offs never void anything, so a full replay would reach
  the same state within one more round. Appending is allowed only when the
  last full replay was stable with a round to spare (below ADR 0022's bound
  of 8); otherwise it replays.

Anything else (a message concurrent with a stored one, the cases above)
replays the whole log as before. `Group::matches_full_replay` compares the
state with a full replay; the property test checks it after every insert of
random concurrent histories in three delivery orders.

## Alternatives considered
- **Checkpoints, replaying from just before a late message's place:** also
  handles concurrent messages, but the replay reads revocations, guardian
  links and cancels from anywhere in the log, so a checkpoint isn't simply
  a prefix's state. Left for later (K3).
- **Snapshots of the state on disk:** helps restart only; still O(n) per
  message.

## Consequences
- Good: in-order delivery costs one step per message (2,000 messages:
  0.34 s instead of 5.8 s in a release build, signature checks included).
  Same state as before, by construction and by test.
- Bad / costs: two ways to reach the state; the equivalence is checked by
  tests rather than by having one code path. Concurrent and late messages
  still replay everything (K3).
- Follow-up work: checkpoints for out-of-order messages; insert a reloaded
  group in one batch (K3).

## Affected modules, flows and docs
- Modules: `firl-rules`
- Flows: `docs/architecture/flows/group-membership-change.md`
- Protocol docs: none (no record or encoding change)
