# firl-engine

> The protocol engine: pure logic for encryption sessions and sync (and, later, the meeting handshake and recovery).

**Consensus-critical:** yes
(Yes = every phone must run identical logic. Changes need a protocol version, an ADR and user approval.)

## Purpose
Turns the rules' decision about **who** may read a group into **keys**: Olm
pairwise sessions tied to identity keys, and Megolm sending sessions that are
shared only with the current readers and rotated when they change (PLAN.md
§5, ADR 0004, ADR 0024).

## Responsibilities
- `sessions`: device keys, pairwise Olm sessions (Hello / reply), sealing and
  opening chat messages with Megolm, sharing session keys over Olm, rotation
  after 100 messages, 7 days, or any change of readers.
- `sync` (1.8, ADR 0018, ADR 0028): version vectors and summaries, the
  first-responder fetch planner (membership changes first), and the
  responder that answers only current members.

**Not responsible for:**
- Deciding who is a member (`firl-rules`), signing (`DeviceSigner` via a
  closure), delivering messages (`firl-node` / the simulator), storing
  sessions (`Store`, roadmap 1.7).
- Delivering sync requests (the transport / `firl-node`; the simulator in
  tests). The meeting handshake and recovery move here from
  `firl-prototype` in later roadmap steps.

## Public API
- `sessions::Sessions`: `new(me)`, `device_keys(created_at, sign)`,
  `add_peer(DeviceKeys)`, `start(peer) -> Direct`, `has_session(peer)`,
  `receive(&Direct) -> Received`, `seal_sync(peer, group, payload)` (ADR 0030), `seal_relay(peer, RelayNote)` (ADR 0043), `reshare(peer) -> Vec<Direct>` (K22: keys owed to a reader who had no pairwise session when a session started; call when a session with them appears), `seal(group, readers, now, plaintext) ->
  Sealing`, `open(group, author, &Sealed)`, `end_group(group)`, `save(pickle_key)` / `restore(me, bytes, pickle_key)` (1.7: every vodozemac state as an encrypted pickle; `RestoreError`).
- `Sealing { sealed, rotated, shares, missing }`, `Received::{Hello,
  GroupKey, Sync}`, `Payload` (decrypted bytes, never printed), `SessionError`, `OpenError`.
- `ROTATE_AFTER_MESSAGES` (100), `ROTATE_AFTER_SECS` (7 days).
- `sync::{VersionVector, Summary, Request, Response, respond, Planner, Fetch}`:
  `Summary { have, membership }` (`Summary::of(&Group)`; ADR 0028),
  `Planner::new(mine)`, `on_summary(peer, Summary) -> Vec<Fetch>` (membership
  changes first; at most `PLAN_AHEAD_PER_AUTHOR` per author and
  `PLAN_PER_SUMMARY` in all, K47, ADR 0052), `next_window() -> Vec<Fetch>`
  (what the summaries claimed beyond the last window),
  `on_received(author, seq)`, `on_peer_failed(peer) -> Vec<Fetch>`,
  `outstanding()`; `respond(&firl_rules::Group, requester, &Request)`
  (`Response::Denied { proof }`: the signed messages showing a former
  member they're out, ADR 0029); `learn_exit(&mut Group, me, proof, now) ->
  bool` (K5); `seal_reply(&mut Sessions, requester, group, &Response)` /
  `open_reply(&mut Sessions, peer, group, &Direct) -> Result<Response,
  ReplyError>` (every reply sealed to the asker over Olm, K23, ADR 0030);
  `admit(&Group, &Envelope, now) -> Result<(), Refused>` (run before
  `Group::insert` on anything received: `Refused::FromTheFuture` for a
  message dated more than `MAX_AHEAD_SECS` (5 min) after this phone's
  clock, K29; `Refused::PendingFull` past `PENDING_PER_AUTHOR` (1,000) or
  `PENDING_PER_GROUP` (5,000) waiting, K4).

## Commands / events
None yet (the node will wrap these in commands/events).

## Ports
- **Uses:** none directly: signing is passed in as a closure, time as an
  argument (also `admit`'s `now`). vodozemac takes randomness from the OS itself (ADR 0024, K19).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto`, `firl-protocol`, `firl-rules`
  (the group log `respond` reads). External:
  `vodozemac` 0.11 (default features off; Apache-2.0; Olm/Megolm, audited),
  `serde` 1 (saved form).
  Dev: `p256` (test signer).
- **Used by:** `firl-prototype` (simulator).

## Invariants & security guarantees
- Session keys go only to the readers passed in; a removed member, someone
  who left, or a moved key gets nothing new (`a_removed_member_cant_read_new_messages`).
- A newcomer can't read what was sent before they got the key
  (`a_newcomer_cant_read_what_was_sent_before_they_joined`).
- A session key opens only its sender's messages in its own group
  (`a_session_key_only_opens_its_own_authors_messages`).
- Pairwise sessions are tied to signed device keys: forged keys and Hellos
  from other keys are refused (`forged_device_keys_are_refused`,
  `a_hello_from_keys_other_than_the_senders_is_refused`); a replayed Hello
  can't break a session (`a_replayed_hello_doesnt_break_the_session`).
- A reader who had no pairwise session when a session started gets its key once a session appears, once, and only while still a reader (`a_reader_gets_the_key_once_a_session_appears`, `nobody_gets_a_key_reshared_after_leaving_the_readers`).
- Rotation after 100 messages or 7 days (`sessions_rotate_after_100_messages_or_7_days`).
- Saved sessions are encrypted under the pickle key and restore only with it, for the same identity (`saved_sessions_reveal_no_keys_or_content`, `restoring_with_the_wrong_key_or_identity_fails`); a restart loses nothing (`sessions_carry_on_after_a_restart`).
- Sync replies are sealed to the member who asked: nobody else can open them,
  and the asker takes them only from the phone asked, about the group asked
  (`only_the_asker_opens_a_reply_from_the_phone_asked`; prototype
  `sync_replies_hide_membership_from_passing_phones`).
- Malformed sync input never makes a phone panic (found by fuzzing, roadmap
  1.11): a backwards `Fetch` gets an empty answer
  (`a_backwards_fetch_gets_an_empty_answer`), a message numbered 0 waits
  (`a_message_numbered_zero_is_admitted_without_panicking`). A summary
  claiming huge numbers is planned a bounded window at a time
  (`a_summary_claiming_two_to_the_sixty_messages_is_planned_quickly_k47`,
  `the_largest_number_is_planned_without_overflow_k47`,
  `an_honest_long_catch_up_comes_a_window_at_a_time_k47`; K47, ADR 0052).
- Sync answers only current members of the group (`only_members_are_answered`);
  a former member is refused with the messages that put them out, and an
  empty or unrelated proof never makes a phone think it's out
  (`a_member_who_left_gets_the_proof`,
  `an_empty_or_unrelated_proof_doesnt_put_a_member_out`);
  when several phones have the same messages, the first to answer is asked,
  and a phone that drops out hands its part to the next
  (`the_first_responder_is_asked_for_what_it_has`,
  `a_dropped_peers_part_goes_to_the_next_responder`).
- At most 1,000 messages per author and 5,000 per group wait for their
  dependencies; more are turned away (fetched again later), while messages
  that can be stored at once always pass, so the limit never changes the
  log phones agree on (`one_author_cant_fill_the_waiting_list`,
  `many_authors_cant_fill_the_waiting_list_either`).
- A message dated more than 5 minutes ahead of this phone's clock is held
  back (not stored, so not passed on) until its time, so one member can't
  push honest phones' times forward (`messages_dated_far_ahead_wait_for_their_time`;
  prototype `a_message_dated_far_ahead_doesnt_spread_until_its_time`).
- Ciphertext and key shares reveal nothing to a passing phone
  (`passing_phones_see_no_content_or_keys`); session keys are never printed
  (`DirectBody`'s `Debug`).

## Errors
- `SessionError`: drop the pairwise message (bad or unknown keys, not for
  this phone, wrong sender, undecryptable, newer version).
- `OpenError::NoKey`: show the message as locked (sent before joining, or
  key not arrived yet); `Undecryptable`: drop it.

## Testing
- `tests/sessions.rs` (21): pairwise set-up, reading, removal, newcomers,
  rotation, binding of keys to author and group, damage, forged keys, wrong
  sender, replay, missing sessions and re-sharing their keys once a session
  appears (both sides, never after leaving the readers, kept across a restart); saving and restoring (sessions carry on,
  nothing readable in the save, wrong key or identity refused).
- `tests/sync.rs` (16): replies opened only by the asker, only from the phone asked, only for the group asked; no session, no reply; refusals carry a proof that only signed records can make, membership changes fetched before chat, first responder asked, dropped peer's part moved on,
  only members answered, waiting list limited per author and per group,
  far-future messages held back, malformed requests and numbers (1.11).
- Fuzzing (roadmap 1.11): `core/fuzz` targets `sync` (requests, replies,
  summaries, the planner) and `direct` (Olm and Megolm input, saved
  sessions); `docs/testing.md`, "Fuzzing".
- Scenarios in `core/crates/firl-prototype/tests/encryption.rs` and
  `tests/scenarios.rs` (sync).
- Run: `cd core && cargo nextest run -p firl-engine`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/send-message.md`, `session-rotation.md`,
  `meeting.md`, `recovery-qr.md`, `sync-catch-up.md`
- ADRs: 0004, 0018, 0024, 0025, 0028, 0029, 0030
