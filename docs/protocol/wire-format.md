# Wire format

**Status:** encoding, frames, versions and signing bytes implemented in `firl-protocol` (ADR 0020, roadmap 1.2). Record fields: `records.md`.

## Encoding
- **postcard 1.x**, decoded **canonically**: bytes are accepted only if re-encoding the decoded value gives exactly the same bytes (no over-long varints, no trailing bytes, maps in key order). `firl_protocol::decode_canonical` for plain values, `from_frame` for records.
- Integers are postcard varints; strings and byte strings are length-prefixed; `Option` is `00` / `01 ‖ value`; enums are a varint variant index then the fields. Record types use `BTreeMap`/`Vec`, never `HashMap`. Reordering a record's fields is a protocol change.

## Frames
Every record crosses the network (and will be stored) as a frame:

```text
frame = version (varint u16) ‖ kind (1 byte) ‖ record (postcard)
```

| kind | record |
|---|---|
| 0 | never used |
| 1 | `MetCert` |
| 2 | `GuardianCert` |
| 3 | `Approval` |
| 4 | `Message` (group envelope) |
| 5 | `KeyRotation` |
| 6 | `KeyRevocation` |
| 7 | `ContactRevocation` |
| 8 | `ApprovalRevocation` |
| 9 | `GuardianshipEnd` |
| 10 | `RemovalVote` |
| 11 | `RecoveryCert` |
| 12 | `KeyChangeCancel` |
| 13 | `DeviceKeys` |
| 14 | `Direct` (Olm message) |
| 15 | `EndpointCert` (ADR 0033) |
| 16 | `PacketFrame`: a packet between two phones (ADR 0033) |

A reader checks, in this order: header readable → **version supported** → kind known and the one expected → record parses → the record's own `version` equals the header's → canonical. A version newer than the reader's is refused **before the body is parsed**, so a newer phone's records are never misread. Errors: `FrameError::{Malformed, NonCanonical, Version, UnknownKind, WrongKind, VersionMismatch}`.

Example (from `frame_layout_is_pinned`): `01 04 01 ac02 02 6869 …` = version 1, kind 4, record version 1, then the fields.

## Versions
- Every record has a signed `version: ProtocolVersion` field. **Current: 4** (3: words moves, ADR 0069; 4: the K220 majority rule for words moves in group chats, which changes what a words apply needs). A build reads `OLDEST_SUPPORTED..=CURRENT`: its own version and the previous one, so a breaking change takes two releases.
- Too new → `VersionError::TooNew` (the app can say "update to talk to Sam"); too old → `TooOld`. The rules also refuse a record of an unsupported version handed to them directly (`Reject::UnsupportedVersion`).
- Consensus-critical behaviour changes need a new version and only activate when all members of a group support it.
- The QR payload and the meeting handshake get version fields with roadmap 2.3.

## Signing bytes and domain separation
Every signature covers `encode((label, version, fields))`:

| label | signed by | fields |
|---|---|---|
| `firl/metcert` | both people | `CertBody` |
| `firl/guardian` | parent and child | `GuardianBody` |
| `firl/approval` | parent | `(parent, child, contact, created_at)` |
| `firl/msg` | author | `(group, author, seq, deps, sent_at, body)` |
| `firl/key-rotation` | each authority key, then the new key | `RotationBody` |
| `firl/key-revocation` | each authority key | `RevocationBody` |
| `firl/unfriend` | `by` | `(by, other, created_at)` |
| `firl/approval-revocation` | parent | `(parent, child, contact, created_at)` |
| `firl/guardianship-end` | parent | `(parent, child, created_at)` |
| `firl/removal-vote` | voter | `(group, voter, target, created_at)` |
| `firl/recovery-cert` | the key, and the recovery key if any | `RecoveryBody` |
| `firl/key-change-cancel` | the key | `(key, created_at)` |
| `firl/device-keys` | the identity key | `(key, curve25519, prekey, created_at)` |
| `firl/endpoint` | the identity key | `(identity, endpoint, relay, created_at)` |

So a signature for one record type or version can never be reused as another.

- **Signatures:** ECDSA P-256 over SHA-256 of the signed bytes, from the hardware key (ADR 0002). Encoding (ADR 0019, `firl-crypto`):
  - public keys: SEC1 **compressed**, 33 bytes (`02`/`03` + x); only standard SEC1 is accepted when parsing;
  - signatures: raw **`r ‖ s`**, 64 bytes, **low S only** (high-S twins are rejected);
  - in postcard both are a length-prefixed byte string (1-byte length + 33 / 64 bytes).
  The prototype uses this too (via `DeviceSigner`).

## Network packets (ADR 0033)
Between two phones over iroh (ALPN `firl/1`): one QUIC bidirectional stream
per exchange (the caller's `Cert`, one request, one answer); each packet is
`length (u32 big-endian, ≤ 1 MiB) ‖ frame`, the frame being kind 16
(`PacketFrame { version, packet }`). The receiver answers nothing unless the
`Cert` is valid, from a contact (or the code being met, dev only), and names
the QUIC-authenticated remote endpoint id.

| packet | answer | meaning |
|---|---|---|
| `Cert(EndpointCert)` | `Ack` / `Refused` | who is calling |
| `Direct(Direct)` | `Ack` | Olm message (Hello, group key) |
| `Ask { group, request }` | `Reply { group, sealed }` / `Refused` | sync request (encoded `firl_engine::sync::Request`), answer sealed to the asker (ADR 0030) |
| `Poke { group }` | `Ack` | "sync this group with me" |
| `ProofsAsk { members }` | `Proofs(ProofSet)` / `Refused` | MetCerts and links with those people only |
| `Meet { sig, device_keys, cert }` | `Meet { … }` / `Refused` | dev-only second half of a pasted-code meeting |
| `LostCert(RecoveryCert)` | `Ack` / `Refused` | v2, ADR 0063: a friend gives the new phone the lost key's recovery cert, after meeting it in person |
| `VouchAsk(RotationBody)` | `Ack` / `Refused` | v2: the new phone asks a chosen friend to sign; answered later with `Vouch` once the friend's owner confirmed |
| `Vouch { body, sig }` | `Ack` / `Refused` | v2: a friend's signature over the rotation body |
| `Vouched(KeyRotation)` | `Ack` / `Refused` | v2: the complete rotation, for the friend to publish |
| `MoveHint { old }` | `Ack` / `Refused` | v3 (ADR 0069, item 4): a contact that has seen a words move from `old` tells a chat-mate to look at `old`'s slots now. Only the key; accepted from contacts only; the receiver's lookup verifies everything |
| `MailboxDeposit { deposit }` | `MailboxKept { held_until, proof }` / `Refused` | friend mailboxes (ADR 0043 §8): a deposit sealed to the answerer (below), naming whose mail it is; kept only if the answerer's owner agreed to hold that friend's mail |
| `MailboxPass { holder, deposit }` | `Ack` / `Refused` | "pass this deposit to `holder`", so the holder doesn't see who it is from; `Ack`: the answerer knows the holder and will try |
| `MailboxPassed { deposit, receipt }` | `Ack` | the go-between says what became of it: `deposit` is `BLAKE3("firl/mailbox-deposit-id/1" ‖ deposit)`, `receipt` the holder's `(held_until, proof)`, or none |
| `MailboxFetch { slot }` | `MailboxBlobs(blobs)` / `Refused` | `slot`'s own phone picks up its mail: the blobs kept, oldest first, up to 512 KiB per answer |
| `MailboxAck { slot, ids }` | `Ack` / `Refused` | `slot`'s phone has taken these blobs; the answerer deletes them |
| `MailboxKept { held_until, proof }` | (answer only) | the holder's receipt: `proof` is `BLAKE3("firl/mailbox-receipt/1" ‖ receipt key (32) ‖ held_until (u64, big-endian) ‖ letter)`, with the receipt key from inside the deposit; the sender compares it with its own. No signature: a phone's identity key works only shortly after an unlock |

### Mail held by friends (ADR 0043; not consensus-critical)
Sealed with HPKE base mode, X25519 + HKDF-SHA256 + ChaCha20-Poly1305
(`firl-mailbox`), each time with a fresh ephemeral key; `sealed` is
`encapsulated key (32) ‖ ciphertext`.
- **Letter**, to the receiver's mailbox key, `info` = `firl/mailbox-letter/1`:
  `length (u32 big-endian) ‖ encoded Direct ‖ zeros`, padded so the whole
  sealed letter is exactly 1, 4 or 16 KiB.
- **Deposit**, to the holder's mailbox key, `info` = `firl/mailbox-deposit/1`:
  `receiver's identity key (33) ‖ receipt key (32) ‖ letter`. The receipt
  key is random and new for every deposit.

The `Direct` in a letter is one from the sender's outbox, or a sync reply
(`Response::Messages`) with messages the sender wrote.

### Wake-up tokens (ADR 0046; not consensus-critical)
Only a phone and the wake-up server read these; no group depends on them.
A token is always 567 bytes:
`"FW" ‖ version 1 ‖ key id (first 4 bytes of the server's X25519 key) ‖ HPKE encapsulated key (32) ‖ ciphertext (512 + 16)`.
HPKE (RFC 9180) base mode, X25519 + HKDF-SHA256 + ChaCha20-Poly1305, info
`firl/wake-token/1`, the 7-byte header as associated data. Plaintext:
`kind (1: UnifiedPush endpoint, 2: FCM token, 3: kept for APNs) ‖ length (u16 big-endian) ‖ address (UTF-8) ‖ zeros` to 512 bytes;
anything else (padding, kind, characters) is refused. Phones send it as the
whole body of `POST /wake`. `firl-wake` is the only implementation.

### Over a byte pipe (Bluetooth; ADR 0044)
The same packets, over a link that carries an ordered, reliable stream of
chunks of at most its MTU (`firl_ports::BytePipe`). One pipe per exchange:

```
caller   → "firl/1" ‖ len ‖ Cert frame ‖ len ‖ request frame
answerer → len ‖ answer frame, then closes the pipe (or closes it unanswered)
```

`len` is a u32 big-endian, at most 1 MiB. The bytes are cut into chunks of
at most the MTU wherever they fall (inside a `len` too), with no per-chunk
header, and joined again on the other side. The answerer refuses, before
reading on and without looking at any packet: first bytes other than
`firl/1`, a `len` over 1 MiB, and a pipe closed mid-message. The caller's
endpoint id is the one the link authenticated; the `Cert` must name it, as
over iroh.
