# ADR 0023: Recovery keys, recovery certs and key changes in groups

- **Status:** accepted (approved by the user 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes

## Context
Roadmap 1.5: a lost phone must not mean a lost identity (ADR 0008, PLAN.md
§3.5). The recovery key is printed as 24 words / a QR; a `KeyRotation`
(ADR 0021) moves the old key to the new phone's key; groups, contacts and
guardian links carry over; old message history doesn't (fresh start);
friends-signed changes wait 48 h and the old key can cancel. Every phone must
derive the same recovery key from the words and decide the same way whether
a key change is allowed in a group.

## Decision
**Recovery key (firl-crypto `recovery`).**
- 32 bytes of entropy from the caller's secure random source.
- Words: standard **BIP39 English**, 24 words (256 bits + 8-bit SHA-256
  checksum), implemented in-crate with the official wordlist embedded
  (hash-checked); cross-checked against the `bip39` crate in tests.
- Key: scalar = BLAKE3(`"firl/recovery-key/v1"` ‖ entropy ‖ counter as u32
  big-endian), first counter giving a valid scalar. Pinned by a test vector
  computed independently.
- QR: `"FIRLRK"` ‖ `0x01` ‖ entropy ‖ SHA-256(entropy)[..4].
- Signing is the same ECDSA as everywhere (RFC 6979, low S). The secret is
  wiped on drop and never printed.

**New records** (frame kinds 11 and 12):
- `RecoveryCert { version, key, recovery?, friends[], created_at }`, signed
  by `key` **and** by `recovery` (if any). Friends: none or ≥ 3, strictly
  increasing; no key appears twice.
- `KeyChangeCancel { version, key, created_at }`, signed by `key`: cancels a
  friends-signed change of `key` if `change.created_at ≤ cancel.created_at <
  change.effective_at`, so cancels can't be signed in advance.

**Message changes:** `Body::Create` and `Body::Add` carry `recovery` certs;
new `Body::KeyChange(KeyChange)` with `Rotation { rotation, recovery? }`
(the new key's cert), `Revocation`, `Cancel`.

**Rules (firl-rules).**
- **Registry:** a group registers each member's recovery cert from the
  `Create` (members), `Add` (only the newcomer's) or `Rotation` (only the
  new key's). **The first cert for a key wins and never changes**, so a
  thief can't name their own recovery key later.
- **Authority and rank:** `Device` (rank 0, always); `Friends` (rank 1: all
  signers among the registered friends, posted at or after `effective_at`,
  no valid cancel anywhere in the log); `RecoveryKey` (rank 2: the registered
  recovery key); `Parent` (rank 2: a guardian of the key in the log).
- **Rotation:** the old key must be active, or already changed by a
  **lower** rank, in which case that change is overruled and the key it
  moved to is revoked. The new key must not be known to the group. Effects:
  old key `Moved` (its messages the rotation hadn't seen are void), new key
  active with the same standing. Revocation: the key becomes `Revoked`, same
  cut-off and overruling.
- **Who posts:** any active member, or the new key itself (its rotation of a
  key the group knows is let into the log).
- **Carry-over:** before running policies, keys in MetCerts, guardian links,
  approvals and revocations are mapped to each person's current key, so
  meetings, links and approvals made with the old key count for the new one.
- A moved or revoked key can't be added back; votes don't carry over.

**Simulator:** every phone sets up a recovery key; recovery certs are
exchanged at meetings and carried into groups; `recover_from_words` finds the
old key through a reachable contact's recovery cert, signs the rotation with
the recovery key and the new key, and contacts post it into shared groups
and hand back MetCerts, recovery certs and group logs.

Protocol version stays **1**: nothing has shipped.

## Alternatives considered
- **The `bip39` crate as a normal dependency:** four more crates in a
  consensus crate for ~40 lines of encoding; kept as a dev-dependency to
  cross-check instead.
- **Deriving the key with BIP39's PBKDF2 seed:** slow, and built for HD
  wallets; we only need one key. A hash-to-scalar with a domain label is
  simpler to reimplement on iOS.
- **Latest recovery cert wins:** a thief holding the unlocked phone could
  register their own recovery key. First-wins plus "move to a new key with a
  new cert" covers legitimate changes.
- **No ranks (first change wins):** a thief who moves the stolen phone's key
  first would lock the owner out for good.
- **Friends authority off until Phase 5:** the 48 h wait and cancel are in
  1.5's scope; registering friends in the same cert lets them be tested now.

## Consequences
- Good: lose a phone, recover from the words, keep chatting in every group
  (scenario passes); a thief with the old phone is cut off and loses to the
  recovery key in either order; forged recovery keys and unchosen friends
  have no power.
- Bad / costs (tracked in `docs/known-issues.md`):
  - **Fresh start is not yet real in the prototype:** the new phone receives
    the group logs (needed for membership), and without encryption it can
    read old texts. 1.6 must give the new key no old session keys (K13;
    resolved by ADR 0024).
  - The old key can cancel social recovery forever while the thief holds it
    (PLAN.md accepts this; the owner uses the QR instead) (K14).
  - New groups made after recovery don't know the move, so MetCerts with the
    old key don't count there until a rotation is carried in (K15).
  - The old key's last messages that the rotation's poster hadn't seen are
    void (K16).
  - `MovedNotice` (directory lookup) comes with networking, 2.5 (K17).
- Follow-up: `firl-engine` recovery flow, `:feature-recovery` UI (Phase 3),
  social recovery in person (Phase 5).

## Affected modules, flows and docs
- Modules: `firl-crypto` (`recovery`), `firl-protocol` (records, `Body`),
  `firl-rules` (key changes), `firl-prototype` (simulator).
- Flows: new `docs/architecture/flows/recovery-qr.md`.
- Protocol docs: `docs/protocol/records.md`, `docs/protocol/wire-format.md`.
