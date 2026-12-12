# firl-engine

> The protocol engine: pure logic for encryption sessions (and, later, sync, the meeting handshake and recovery).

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

**Not responsible for:**
- Deciding who is a member (`firl-rules`), signing (`DeviceSigner` via a
  closure), delivering messages (`firl-node` / the simulator), storing
  sessions (`Store`, roadmap 1.7).
- Sync, the meeting handshake and recovery move here from `firl-prototype`
  in later roadmap steps.

## Public API
- `sessions::Sessions`: `new(me)`, `device_keys(created_at, sign)`,
  `add_peer(DeviceKeys)`, `start(peer) -> Direct`, `has_session(peer)`,
  `receive(&Direct) -> Received`, `seal(group, readers, now, plaintext) ->
  Sealing`, `open(group, author, &Sealed)`, `end_group(group)`, `save(pickle_key)` / `restore(me, bytes, pickle_key)` (1.7: every vodozemac state as an encrypted pickle; `RestoreError`).
- `Sealing { sealed, rotated, shares, missing }`, `Received::{Hello,
  GroupKey}`, `SessionError`, `OpenError`.
- `ROTATE_AFTER_MESSAGES` (100), `ROTATE_AFTER_SECS` (7 days).

## Commands / events
None yet (the node will wrap these in commands/events).

## Ports
- **Uses:** none directly: signing is passed in as a closure, time as an
  argument. vodozemac takes randomness from the OS itself (ADR 0024, K19).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto`, `firl-protocol`. External:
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
- Rotation after 100 messages or 7 days (`sessions_rotate_after_100_messages_or_7_days`).
- Saved sessions are encrypted under the pickle key and restore only with it, for the same identity (`saved_sessions_reveal_no_keys_or_content`, `restoring_with_the_wrong_key_or_identity_fails`); a restart loses nothing (`sessions_carry_on_after_a_restart`).
- Ciphertext and key shares reveal nothing to a passing phone
  (`passing_phones_see_no_content_or_keys`); session keys are never printed
  (`DirectBody`'s `Debug`).

## Errors
- `SessionError`: drop the pairwise message (bad or unknown keys, not for
  this phone, wrong sender, undecryptable, newer version).
- `OpenError::NoKey`: show the message as locked (sent before joining, or
  key not arrived yet); `Undecryptable`: drop it.

## Testing
- `tests/sessions.rs` (16): pairwise set-up, reading, removal, newcomers,
  rotation, binding of keys to author and group, damage, forged keys, wrong
  sender, replay, missing sessions; saving and restoring (sessions carry on,
  nothing readable in the save, wrong key or identity refused).
- Scenarios in `core/crates/firl-prototype/tests/encryption.rs`.
- Run: `cd core && cargo nextest run -p firl-engine`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/send-message.md`, `session-rotation.md`,
  `meeting.md`, `recovery-qr.md`
- ADRs: 0004, 0024, 0025
