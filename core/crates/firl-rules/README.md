# firl-rules

> The group rules every phone runs: from the same signed messages, every phone derives the same members, whatever order the messages arrived in.

**Consensus-critical:** yes
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
A group has no server. Each phone keeps its own copy and must agree with every
other phone on who is in it, even when people add, leave, vote, unfriend and
revoke at the same time while offline (PLAN.md §4, ADR 0015, ADR 0022).

## Responsibilities
- The group log: stores correctly signed messages once their dependencies are
  present; refuses bad signatures, unsupported versions, equivocation and
  self-`deps`; keeps strangers' messages out.
- One deterministic order (causal order, ties broken by entry id) and a
  replay that marks each message applied or void: a message that had seen
  everything stored is applied on top of the state, anything else replays
  the whole log; both give the same state (ADR 0026).
- Policies (ADR 0014): `MeetPolicy` (everyone has met everyone),
  `GuardianPolicy` (supervised children only with approved people).
- Effects: leaving, majority-vote removal, the unfriender leaves (ADR 0005),
  the child leaves when an approval is revoked (ADR 0009), revocations win
  over concurrent adds unless they were final, cut-off of removed members'
  racing messages.
- Times (ADR 0027): a message dated before anything in its causal past is
  void; votes are judged live at their message's `sent_at`.
- Key changes (1.5, ADR 0023): rotations and revocations checked against the
  key's authority in this group (registered recovery key, a majority of the
  chosen friends (at least 3) after 48 h unless cancelled, the parent, or the device), conflicts settled
  by rank, and records made with an old key counting for the new one.
  `Create`/`Add` may carry members' earlier moves that prove themselves
  (by the old key, or its recovery key with the old key's recovery cert),
  so groups made after a recovery count old MetCerts (K15, ADR 0031).

**Not responsible for:**
- Building and signing messages (the app layer / `firl-engine`; the prototype
  does it in `Replica`).
- Fetching messages (sync: `firl-engine`), storing them (`Store` port, 1.7),
  encryption (1.6).
- A later recovery cert a key posts (`KeyChange::RecoveryUpdate`, ADR 0063) counts 48 hours after its message unless the key cancels; a key change's authority is judged by the cert that counted at the change's `created_at` (`Group::recovery_cert_at`). A cert not newer than the known one: `Reject::StaleRecoveryCert`.

## Public API
- `Group::new(group_id)`, `insert(envelope) -> Result<(), Reject>`.
- `replay_from_scratch`, `matches_full_replay` (does the incrementally built
  state equal a full replay?), `most_replay_rounds` (the most rounds a full
  replay of this copy needed; `REPLAY_ROUNDS` = 8 is the rules' bound, K7,
  ADR 0053), `full_replays` (count, for tests and
  benchmarks).
- Queries: `name`, `is_active`, `status` (`Active` / `Left` / `Removed`),
  `active_members`, `outcome(author, seq)` (`Applied` / `Void(reason)`), `has`,
  `last_seq`, `version_vector` (also the next message's `deps`), `latest_time`
  (the next message's `sent_at` must be at least this), `range`,
  `texts`, `pending_count`, `was_named`, `exit_proof` (the part of the log that shows a former member they're out, ADR 0029), `membership_heads` (sync fetches up to these first, ADR 0028), `pending_by`, `is_pending`, `would_wait` (for the sync layer's waiting limit, K4), `has_revocation`, `needs_ack` (post a `Seen`?),
  `chats` (applied chat messages, still sealed), `envelopes` (every message held, for saving), `order`, `outcomes_in_order`, `current_key` (where a key moved to), `recovery_cert`.
- `Status`: `Active`, `Left`, `Removed`, `Moved`, `Revoked`.
- `policy::{Policy, Context, MeetPolicy, GuardianPolicy, standard_policies}`.
- `Reject`: why a message was refused or is void.

## Commands / events
None (library API; `firl-engine` will wrap it in commands and events).

## Ports
- **Uses:** none (sans-IO: no clock, randomness, disk or network; times come
  from the records themselves).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto` (record signatures, BLAKE3 entry
  ids), `firl-protocol` (records, frames). No external crates.
  Dev-dependencies: `proptest`, `p256` (test signer).
- **Used by:** `firl-prototype`, `firl-engine` (sync reads the group log).

## Invariants & security guarantees
- Same stored messages ⇒ same order, same outcomes and same members on every
  phone (`same_messages_same_state_in_any_order`,
  `messages_before_create_in_the_order_are_void`).
- Applying in-order messages on top of the state gives exactly a full
  replay's state (`same_messages_same_state_in_any_order` checks it after
  every insert; `tests/incremental.rs`); in-order delivery never replays
  (`messages_that_saw_everything_never_replay_the_log`).
- Never two active members without a valid, un-revoked MetCert
  (`adding_someone_who_hasnt_met_everyone_is_void`, property test;
  prototype `racing_adds_that_break_all_pairs_keep_exactly_one`).
- Forged or other-version messages are never stored
  (`forged_signatures_are_refused_and_not_stored`,
  `newer_protocol_versions_are_refused`).
- An author can't have two different messages with the same number
  (`equivocation_is_refused_and_the_first_copy_kept`).
- Strangers can't add to the log (`strangers_messages_never_enter_the_log`).
- Only a guardian's approval revocation counts
  (`approval_revocation_from_a_non_guardian_is_void`); a record counts only
  when its signer posted it (`records_posted_by_someone_else_are_void`).
- Revocations win over concurrent adds; removed members' racing messages are
  void (prototype `tests/rules.rs`).
- An action is final once every other member acknowledged it before
  learning of a revocation; a revocation with stale `deps` then can't undo
  it, but still takes effect (`a_stale_unfriend_cannot_undo_an_add_everyone_acknowledged`,
  `an_unacknowledged_add_still_loses_to_a_concurrent_unfriend`). That
  revocation is then applied itself, never void by its own effect, wherever
  the entry ids put it (`an_excused_revocation_is_never_void_by_its_own_effect_k31`,
  ADR 0049). If its effect took nobody out there (the unfriender wasn't a
  member yet), it still takes effect at its own turn
  (`an_unfriend_racing_an_add_before_the_unfrienders_own_add_still_counts_k156`,
  ADR 0067).
- Two people separated by an unfriend are never both active (property test).
- A message can't be dated before anything it had seen, and an expired vote
  can't be revived by backdating (`a_message_dated_before_what_it_had_seen_is_void`,
  `a_message_is_judged_by_everything_it_had_seen_not_only_its_deps`,
  `a_backdated_vote_cannot_revive_an_expired_one`,
  `vote_liveness_is_judged_at_the_posting_time`,
  `a_vote_dated_after_its_message_is_void`; ADR 0027).
- A key moves only with power over it in this group (`a_recovery_key_that_isnt_registered_has_no_power`, `friends_who_were_not_chosen_have_no_power`; friends must be a majority of the chosen ones, at least 3: `social_recovery_needs_a_majority_of_the_chosen_friends_k70`, `three_of_seven_friends_cant_revoke_a_key_but_four_can_k70`, ADR 0050; `a_parent_can_move_their_child_and_nobody_else_can`); the first recovery cert for a key can't be replaced (`the_first_recovery_cert_for_a_key_wins`).
- Numbers from outside never make it panic (found by fuzzing, roadmap 1.11):
  a message numbered 0 waits for good (`a_message_numbered_zero_waits_without_panicking`),
  and `range` with `from > to` is empty (`a_backwards_range_is_empty`).
- The recovery key (or parent) beats a thief's device move, in either order (`the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order`); a moved or revoked key's later messages are void (`a_revoked_key_is_out_and_its_later_messages_void`).

## Errors
`Reject`. `WrongGroup`, `BadSignature`, `UnsupportedVersion`, `Equivocation`
and `BadDeps` mean the message wasn't stored: fetch it elsewhere. Other
reasons mean it is stored but void (check `has`): nothing to do. An app
should check a message on a copy before sending, so it never sends one that
would be void.

## Testing
- `tests/group.rs` (27; `racing_removals_that_undo_each_other_stop_at_the_round_bound_k7` shows cut-offs with no fixed point, K7): storing, waiting, refusing, void cases, finality,
  times (ADR 0027), malformed numbers (1.11).
- `tests/incremental.rs` (6 + 1 ignored benchmark): in-order messages
  applied without a replay, late and concurrent messages, guardian links,
  unfriends and removal cut-offs, each checked against a full replay.
  Benchmark: `cargo test --release -p firl-rules --test incremental -- --ignored --nocapture`.
- `tests/keys.rs` (24, each key change checked against a full replay): recovery, friends' wait and cancel, parent, revocation, thief vs owner, first recovery cert wins, meetings carry over; moves carried in a `Create`/`Add` (K15): old MetCerts count, the move must prove itself, the old key can't join or be overruled afterwards, moves of someone not joining are ignored.
- `tests/convergence.rs` (1 property test, 256 random concurrent histories,
  each delivered in three orders; checks agreement, all-pairs, that no
  unfriended pair ends up together, the state against a full replay
  after every insert, and that no replay goes past the 8-round bound (K7);
  plus `a_history_with_a_cut_off_records_its_replay_rounds`).
- Scenarios with simulated phones: `firl-prototype/tests/rules.rs` (18).
- Fuzzing (roadmap 1.11): `core/fuzz` feeds decoded messages to `insert`
  (targets `frame`, `sync`, `node_packet`); `docs/testing.md`, "Fuzzing".
- Run: `cd core && cargo test -p firl-rules`.
- `tests/recovery_update.rs` (ADR 0063): later certs count after 48 hours, cancelled ones never, stale and backdated ones are refused, and a property test: the outcome is the same in any delivery order (`cert_updates_agree_in_any_order`).

## Related flows & ADRs
- Flows: `docs/architecture/flows/group-membership-change.md`, `sync-catch-up.md`, `send-message.md`
- ADRs: 0063, 0005, 0008, 0009, 0010, 0014, 0015, 0021, 0022, 0023, 0026, 0027
- Flows also: `recovery-qr.md`
