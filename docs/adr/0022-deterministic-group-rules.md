# ADR 0022: Deterministic group rules: causal log, ordered replay, revocations win

- **Status:** accepted (approved by the user 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
Roadmap 1.4 is the rule engine (`firl-rules`): unfriender leaves shared groups
(ADR 0005), a revoked approval makes the child leave (ADR 0009), majority-vote
removal (ADR 0010), **revocations win** over concurrent actions and a
deterministic tie-break for concurrent adds (PLAN.md §4). Every phone must
end in the same state from the same messages, whatever order they arrived in
(ADR 0015). The prototype applied messages in arrival order, so two phones
could disagree, and it couldn't tell "concurrent" from "later".

## Decision
**Messages say what they had seen.** `Envelope` gains (signed):
- `deps`: the highest `seq` the author had stored from each *other* author;
- `sent_at`: the author's time, used for every time-based check of that
  message (guardian end dates, vote expiry).

`Body::Remove { member, last_seq }` is replaced by `Leave`, `Vote(RemovalVote)`,
`Seen` (no content; acknowledges what the author has seen) and
`Revoke(GroupRevocation)` (a `ContactRevocation`, `ApprovalRevocation` or
`GuardianshipEnd` posted into the group).

**The log.** A message is stored when: right group, supported version, valid
signature, `deps` doesn't name the author, and no different message with the
same author and `seq` is stored (else: equivocation, refused). It waits in
`pending` until its author's `seq − 1` and all `deps` are stored, and its
author is named in a stored `Create`/`Add` (strangers can't fill the log).
Stored messages are never removed; ones that break a rule are **void**:
kept, relayed by sync, but without effect.

**One order for everyone.** Stored messages are sorted topologically (edges:
author's `seq − 1` → `seq`, and each dep → message). Among messages ready at
the same time, the one with the smaller **entry id**
`BLAKE3("firl/entry" ‖ frame)` goes first. A message's *causal clock* is
everything it had seen (transitively); "B saw A" means
`clock(B)[A.author] ≥ A.seq`.

**State = replay of that order from scratch** (on each new stored message).
Embedded records are signature-checked once, when their message is stored.
- `Create` must come first in the order, with `seq` 1, the right group id,
  sorted unique `members` including the author; anything before it is void.
- Only active members' messages apply. `Create` and `Add` run the policies
  (ADR 0014): `MeetPolicy` (everyone has met everyone, by MetCerts no
  unfriend cancels) and `GuardianPolicy` (supervised children only with
  approved people, unless the approval is revoked; guardianship ends and
  `ends_at` loosen this).
- **Revocations win:** a `Create`/`Add` is checked against *every*
  `ContactRevocation` / `ApprovalRevocation` in the log that did **not** see
  it, i.e. ones before it or concurrent with it. A concurrent revocation that
  breaks it makes it void. (A `GuardianshipEnd` loosens rules, so only ones the
  action saw count.)
- **…unless the action was already final** (decided by the user 2026-12-12).
  An action `k` is final for a revocation `R` when every member of the group
  as `k` leaves it, other than `R`'s author, has a message that saw `k`
  without having seen `R`. (Only the *first* message that saw `k` is checked:
  later ones see more.) `R`'s author is left out because by definition they
  hadn't seen `k`. "Seen before learning of `R`" matters: if any later
  message counted, honest acknowledgements would eventually make every action
  final, and revocations would never win a real race. A final action stands,
  and every concurrent revocation it was final for **still takes effect right
  after it** (the unfriender / the child leaves). Without that, a revocation
  sorted before the action would have no effect at all, and two people
  separated by an unfriend could end up together. The property test checks
  this ("unfriended pair both active").
- **Acknowledgements:** honest phones post `Seen` whenever the log holds a
  `Create`/`Add` that their latest message hadn't seen (`Group::needs_ack`):
  after each sync, and on joining. Silent members would otherwise keep
  actions from ever becoming final.
- **Effects:** `Leave`: the author leaves. Unfriend with both people active:
  the unfriender leaves (ADR 0005). `ApprovalRevocation` from a guardian of
  the child (a valid `GuardianCert` anywhere in the log), child and contact
  both active: the child leaves (ADR 0009). An approval revocation from a
  non-guardian is void.
- **Votes:** a vote counts if posted by the voter, for this group, against
  an active member. The target is removed when distinct active members with
  votes still live at the completing vote's `created_at` (since ADR 0027: at
  its message's `sent_at`) are **more than half
  of the other active members**.
- **Cut-off:** when someone leaves or is removed by message R, their messages
  that R hadn't seen are void, also ones earlier in the order (racing
  messages). The replay repeats until the set of cut-offs is stable (bounded:
  after 8 rounds every cut-off found so far is kept).
- **Racing adds** are settled by the order: the first one applies, and a
  later one that breaks a rule is void. An Add carries the MetCerts between
  the newcomer and the members its author knew of. Two racing adds therefore
  can't prove the two newcomers met, even if they did: the later one is void
  and the adder adds again (it then succeeds). This never admits two
  strangers.

The prototype's `Replica` becomes a thin wrapper over `firl_rules::Group` and
checks each message on a copy before sending, so an honest phone never sends
a message that would be void. Its phones post held revocations into groups
where they apply, again after every sync. An unfriend goes only into groups
where both people are active (it's private).

Protocol version stays **1**: nothing has shipped (as in ADR 0021).

## Alternatives considered
- **Arrival-order state (prototype):** phones disagree under concurrency.
- **"Lower entry id always wins" between conflicting adds:** impossible in
  general, because conflicts can form cycles (A beats B, B beats C, C beats A).
  An order plus a fold is the standard deterministic answer.
- **Timestamps for ordering:** self-claimed and skewed; used only for record
  lifetimes, never for order.
- **Retro-active revocations only for newer actions (no "concurrent ⇒
  void"):** contradicts PLAN.md §4 "revocations win".
- **Bounding "concurrent" by a time window:** times are self-claimed, so a
  backdated revocation passes any window. The user chose finality instead.
- **Final once every member (including the revoker) acknowledged:** the
  attacker is the revoker, who just never acknowledges, so nothing would
  change.
- **Incremental state instead of a full replay:** faster but much harder to
  get identical everywhere. Snapshots come later (see costs).

## Consequences
- Good: same log ⇒ same state, tested by a property test over random
  concurrent histories in shuffled and reversed delivery orders. Removed
  members can't keep writing by pretending not to know. Revocations reach
  groups even when racing an add.
- Bad / costs:
  - **Stale `deps` (bounded by finality).** `deps` are the author's claim, so
    a member who hasn't posted since an `Add` can post a revocation that
    looks concurrent with it. Finality limits this to adds that some other
    member hadn't acknowledged yet, which is a real race. Remaining: a member
    colluding with the revoker can withhold their `Seen` and keep an add
    unsettled; a phone that's offline for long does the same, honestly.
  - Every membership change costs one `Seen` per member (a few small
    messages per add; adds are rare). Message numbers shift by them (in the
    demo, Eve's first chat message is `#2`).
  - Replay is O(n²) per insert and waits in memory; fine for the simulator.
    1.7 (storage) needs snapshots or incremental replay with the same results.
  - `pending` is unbounded; sync only fetches from members, but the engine
    (1.8) must bound it.
  - A loser of a race (or a removed member) is denied sync, so their phone
    can't learn it lost; the app needs a "you're no longer in this group"
    signal (sync `Denied` is the hint today).
- Open issues are tracked in `docs/known-issues.md` (K1–K9).
- Follow-up work: key rotation/revocation effects in groups (1.5); revocations
  first in sync (1.8); property tests at scale (1.10).

## Affected modules, flows and docs
- Modules: `firl-protocol` (`Envelope.deps`, `sent_at`, `Body`,
  `GroupRevocation`), new `firl-rules`, `firl-prototype`.
- Flows: `docs/architecture/flows/send-message.md`, `sync-catch-up.md`,
  new `group-membership-change.md`.
- Protocol docs: `docs/protocol/records.md`, `docs/protocol/wire-format.md`.
