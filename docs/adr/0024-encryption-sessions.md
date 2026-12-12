# ADR 0024: Encryption sessions: device keys, sealed chat, key sharing and rotation

- **Status:** accepted (approved by the user 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
Roadmap 1.6 puts ADR 0004 (vodozemac: Olm pairwise, Megolm per member per
group, rotation after 100 messages / 7 days / membership change) into code.
Done when: a removed member can't decrypt new messages, and relaying phones
can't read anything. It also has to make "fresh start" after recovery real
(PLAN.md §3.5, K13). Every phone must agree on the record formats, on how a
pairwise session is tied to an identity, and on when keys are shared.

## Decision
**Records** (frame kinds 13 and 14, signing domain `firl/device-keys`):
- `DeviceKeys { version, key, curve25519, prekey, created_at }`, signed by
  the identity key: the phone's Olm identity key and an Olm fallback key to
  start sessions with. Handed over at meetings (and by a recovered phone
  to its contacts). A newer one replaces an older one.
- `Direct { version, from, to, prekey, ciphertext }`: an Olm message between
  two phones, outside any group log. Not signed: only the holder of
  `from`'s Olm keys can make one that decrypts. Its plaintext is a
  canonically encoded `DirectPlain { version, body }` with `body` either
  `Hello` (sets up / confirms a session) or `GroupKey { group, session_key }`.

**Messages:** `Body::Text(String)` is replaced by `Body::Chat(Sealed {
session, ciphertext })`: the author's Megolm session id (its Ed25519 key) and
the Megolm message. There is no plaintext chat in the protocol. Membership
messages (`Create`, `Add`, `Leave`, `Seen`, `Vote`, `Revoke`, `KeyChange`)
stay readable by whoever holds the log, because every phone must check them;
sync will be wrapped in encryption in 1.8.

**Sessions (`firl-engine::sessions`, vodozemac 0.11, Olm and Megolm v1):**
- A pairwise session starts with a `Hello` pre-key message to the peer's
  fallback key and is confirmed by a `Hello` back. A pre-key message is
  accepted only if its sender's Curve25519 key equals the one in the
  sender's signed `DeviceKeys`, and only once per Olm session (replays are
  refused).
- Each member encrypts their chat with their own Megolm session per group.
  A new session starts when **the readers change** (the group's other active
  members as `firl-rules` sees them: anyone added, removed, left, moved or
  revoked), after **100 messages**, or after **7 days**. Its key goes to each
  reader in a `GroupKey` over Olm, at the session's current index, so it
  can't read anything earlier.
- A received key is stored under (group, Olm sender, session id) and only
  opens that sender's messages in that group. The first copy of a key is
  kept.
- vodozemac draws its randomness from the OS itself: an exception to the
  engine being free of randomness (it can't be given the `Rng` port).

**Consequences for groups:** a newcomer reads from when they joined; a
recovered phone gets the logs but no old keys, so old messages stay locked
(fresh start, fixes K13); a removed, departed or moved key gets no new keys.

Protocol version stays **1**: nothing has shipped.

## Alternatives considered
- **Encrypt membership messages too:** every phone, newcomers included,
  must verify the full membership history, so they'd need all old keys.
  Hiding the log from non-members is a sync-layer job (1.8).
- **One-time keys instead of a fallback key:** one-time keys need a key
  server or publishing many keys. The fallback key is used only for the
  first `Hello`, and sessions are confirmed at once (known issue K20).
- **Olm v2 (untruncated MAC):** behind vodozemac's `experimental` feature;
  v1 is the audited, deployed version. Megolm messages are also signed
  (Ed25519).
- **Rotate eagerly when membership changes** (instead of at the next send):
  same result for readers, more messages; the next send always rotates.
- **Sign `Direct`:** Olm already authenticates the sender; signing would cost
  a hardware-key prompt per key share.

## Consequences
- Good: a removed member, someone who left, a thief holding a moved key and
  any relaying phone can't read new messages; newcomers can't read history;
  recovery is a real fresh start (all tested in `firl-prototype`
  `tests/encryption.rs`, `firl-engine` `tests/sessions.rs`).
- Bad / costs (tracked in `docs/known-issues.md`):
  - K19: vodozemac's own randomness: simulator runs aren't byte-for-byte
    reproducible yet (1.9).
  - K20: fallback key reused for every session start.
  - K21: a member who hasn't yet learned of a removal still encrypts for
    the removed person (concurrent messages).
  - K22: a reader with no pairwise session when a session starts never
    gets that session's key (re-share when a session appears).
  - K23: membership messages are readable to anyone holding the log until
    sync is encrypted (1.8).
  - K24: session state is in memory only until storage (1.7).
- Follow-up: storage of sessions (1.7), encrypted sync (1.8), seeded
  randomness in the simulator (1.9), property test "removed/revoked keys
  never get new keys" (1.10).

## Affected modules, flows and docs
- Modules: new `firl-engine` (sessions); `firl-protocol` (records, `Body`);
  `firl-rules` (`chats()`); `firl-prototype` (simulator).
- Flows: `send-message.md`, `meeting.md`, `recovery-qr.md`, new
  `session-rotation.md`.
- Protocol docs: `docs/protocol/records.md`, `docs/protocol/wire-format.md`.
