# ADR 0020: Wire format: canonical postcard in versioned frames

- **Status:** accepted (approved by the user 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
Every phone must encode, decode and sign records identically, and phones
update at different times (PLAN.md §7: each app supports the current and the
previous protocol version). `docs/protocol/wire-format.md` left the encoding
"to be confirmed in Phase 1 with an ADR". The prototype signs postcard bytes.

Postcard's decoder on its own is **not canonical**: it accepts over-long
varints (`81 00` for 1) and ignores trailing bytes, and serde maps decode in
any order. Two different byte strings could then decode to the same record,
which breaks byte-level deduplication and equivocation checks and makes
"what exactly was signed" ambiguous for auditors.

## Decision
- **Encoding:** postcard 1.x (its wire format is stable and specified). Only
  the core (Rust) reads records; the apps never parse them.
- **Canonical decoding:** a value is accepted only if re-encoding it gives the
  exact input bytes (`firl_protocol::decode_canonical`, `from_frame`). Record
  types use `BTreeMap`/`Vec`, never `HashMap`.
- **Frames:** `version (varint u16) ‖ kind (1 byte) ‖ record (postcard)`.
  Kinds: 1 MetCert, 2 GuardianCert, 3 Approval, 4 Message; 0 is never used.
  Readers check, in order: header readable → version supported → kind known
  and expected → record parses → record's own version equals the header's →
  canonical. A newer version is refused before its body is parsed.
- **Every record carries `version: ProtocolVersion`**, and it is signed.
  Current version: **1**. Supported: `OLDEST_SUPPORTED..=CURRENT` (now 1..=1;
  when version 2 ships, version 1 stays readable for one more release).
  Records of an unsupported version are refused by the rules too
  (`Reject::UnsupportedVersion`), never applied under the wrong rules.
- **Signing bytes:** `encode((domain_label, version, fields))`, labels
  `firl/metcert`, `firl/guardian`, `firl/approval`, `firl/msg`. The old
  `/v1` suffixes are dropped because the version is now an explicit field.

## Alternatives considered
- **Deterministic CBOR (RFC 8949 §4.2):** self-describing and widely
  specified, but larger, needs a separate strict-mode library, and nothing
  outside Rust needs to read records.
- **Protocol Buffers:** no canonical encoding; field order and unknown fields
  make byte-exact signing fragile.
- **Hand-written TLV:** full control, but more code to audit and fuzz.
- **Version only in the frame, not in records:** a stored record would lose
  which rules it was signed under.

## Consequences
- Good: one byte encoding per record; version confusion is impossible
  (signed version + header check); newer peers fail cleanly and sync fetches
  from someone else (`newer_peer_is_skipped_and_data_fetched_elsewhere`).
- Rule for writers: a phone keeps **writing** the oldest version every member
  of the group supports, even after it can read a newer one (PLAN.md 17.4:
  new versions activate only when every member supports them). Otherwise a
  friend who hasn't updated can't read records only the updated phone holds
  (manual case P8 shows exactly this). Enforced when `firl-engine` tracks
  members' versions (Phase 1–2).
- Bad / costs: re-encoding on every decode (cheap for small records); the
  postcard encoding is tied to field order, so reordering fields is a
  protocol change.
- Follow-up: records move from `firl-prototype` into `firl-protocol` with
  roadmap 1.3; the QR payload and handshake get versions with 2.3; fuzz
  targets for `from_frame` with 1.11.

## Affected modules, flows and docs
- Modules: `firl-protocol` (new), `firl-prototype`.
- Flows: `docs/architecture/flows/sync-catch-up.md` (records arrive as frames).
- Protocol docs: `docs/protocol/wire-format.md`, `docs/protocol/records.md`.
