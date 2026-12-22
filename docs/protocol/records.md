# Records

**Status:** implemented in `firl-protocol::records` (roadmap 1.3; ADRs 0020, 0021, 0022, 0023, 0024). Applying them in a group is `firl-rules` (1.4, ADR 0022); the "I moved" card (roadmap 2.5, ADR 0047) is no record: see the last table.

Every record carries a signed `version` and travels as a frame of its kind
(`wire-format.md`). Each record's `verify` checks **only itself** (version
supported, shape, signatures). Whether it applies (is the signer a member? a
guardian? is this the registered recovery key?) is a rule.

Times are unix seconds, claimed by the signer.

**Protocol version 2** (ADR 0063, Three Amigos recovery) adds
`KeyChange::RecoveryUpdate` and the vouching packets below. Version 1 records
are still read (`OLDEST_SUPPORTED`); phones on version 1 refuse version 2
records, so every phone in a test must be updated together.

| Kind | Record | Fields (signed) | Signed by | Self-check also requires | Time behaviour |
|---|---|---|---|---|---|
| 1 | `MetCert` | `CertBody { version, a, b, nonce_a, nonce_b, met_at }` | both people | `a < b` | — |
| 2 | `GuardianCert` | `GuardianBody { version, parent, child, created_at, ends_at? }` | parent + child | `parent ≠ child`; `ends_at > created_at` | inactive from `ends_at` (`is_active_at`) |
| 3 | `Approval` | `version, parent, child, contact, created_at` | parent | — | cancelled by a later-or-equal `ApprovalRevocation` |
| 4 | `Message` (`Envelope`) | `version, group, author, seq, deps, sent_at, body` | author | — (`firl-rules` refuses `deps` naming the author) | `sent_at` is the time rules use for this message; a message dated before anything in its causal past is void (ADR 0027) |
| 5 | `KeyRotation` | `RotationBody { version, old, new, created_at, authority }` | each authority key, then `new` | `old ≠ new`; `new` a valid key; authority shape (below) | effective at `created_at` (+ 48 h for `Friends`) |
| 6 | `KeyRevocation` | `RevocationBody { version, key, created_at, authority }` | each authority key | authority shape | effective at `created_at` (+ 48 h for `Friends`) |
| 7 | `ContactRevocation` (unfriend) | `version, by, other, created_at` | `by` | `by ≠ other` | cancels MetCerts between them with `met_at ≤ created_at` |
| 8 | `ApprovalRevocation` | `version, parent, child, contact, created_at` | parent | `child ≠ contact` | cancels approvals of that child+contact (from **any** parent) with `created_at ≤` its own |
| 9 | `GuardianshipEnd` | `version, parent, child, created_at` | parent | `parent ≠ child` | ends that parent's links to the child created at or before it |
| 10 | `RemovalVote` | `version, group, voter, target, created_at` | voter | `voter ≠ target` (to leave, just leave) | live from `created_at` for 7 days (`is_live_at`); in a group, judged at the completing message's `sent_at`, and void if dated after its own message (ADR 0027) |
| 11 | `RecoveryCert` | `RecoveryBody { version, key, recovery?, friends[], created_at }` | `key`, and `recovery` if set | something to recover with; friends none or ≥ 3, strictly increasing; no key twice | the first cert for a key in a group counts at once (ADR 0023); a newer one the key posts (`KeyChange::RecoveryUpdate`, v2) counts 48 h after its message, unless the key cancels in between (ADR 0063) |
| 12 | `KeyChangeCancel` | `version, key, created_at` | `key` | — | cancels a friends-signed change of `key` if `change.created_at ≤ created_at < effective_at` |
| 13 | `DeviceKeys` | `version, key, curve25519, prekey, created_at` | `key` | — | the phone's Olm keys; a newer one replaces an older (ADR 0024) |
| 14 | `Direct` | `version, from, to, prekey, ciphertext` | — (Olm authenticates `from`) | plaintext is a canonical `DirectPlain { version, body: Hello \| GroupKey { group, session_key } \| Sync { group, payload } \| Relay(RelayNote) }` (`Sync`: a sync reply sealed to the member who asked, ADR 0030; `Relay`: friends holding mail, ADR 0043, below) | pairwise, never in a group log; a pre-key message counts only from `from`'s signed Curve25519 key |
| 15 | `EndpointCert` | `version, identity, endpoint, relay?, created_at` | `identity` | `relay` ≤ 256 bytes | "this iroh endpoint is mine"; exchanged at meeting; a newer one replaces an older (ADR 0033) |
| 16 | `PacketFrame` | `version, packet` | — (the connection is authenticated by a contact's `EndpointCert`) | `Packet::{Cert, Direct, Ask, Reply, Poke, ProofsAsk, Proofs, Meet, LostCert, VouchAsk, Vouch, Vouched, MailboxDeposit, MailboxFetch, MailboxBlobs, MailboxAck, MailboxKept, MailboxPass, MailboxPassed, MoveHint, Ack, Refused}` (the four vouching packets: v2; `MoveHint`: v3) | between two phones only, never stored (ADR 0033, `wire-format.md`) |

## Group messages (`Body`)
A message's `seq` counts from 1 per author per group. `deps` is what the
author had seen from **other** authors (highest `seq` per author); with the
author's own `seq - 1` it fixes the message's place in causal order
(ADR 0022).

| Body | Meaning | Applied when (firl-rules) |
|---|---|---|
| `Create { name, salt, members, certs, guardians, approvals, recovery, moves }` (`moves`: carried key changes, see `Add`) | starts the group; id = `GroupId::derive(author, salt, name)` | first in order, `seq` 1, id matches, `members` sorted, unique, include the author; all policies pass |
| `Chat(Sealed { session, ciphertext })` | chat, encrypted with the author's Megolm session (ADR 0024); no plaintext chat exists on the wire | author active |
| `Add { member, certs, guardians, approvals, recovery, moves }` | adds `member` with proof they met everyone; `moves` are `CarriedMove { rotation, old_cert }`s: the newcomer's earlier key changes, so records made with an old key count (ADR 0031; only moves by the old key itself or its recovery key, proven by `old_cert`) | author active, member not active, policies pass against all revocations the add hadn't been seen by |
| `Leave` | author leaves | author active |
| `Seen` | no content: acknowledges what the author has seen (`deps`), so membership changes can become final | author active |
| `Vote(RemovalVote)` | vote to remove `target` | author active and is the voter, right group, target active; removes when votes live at this message's `sent_at` > half the other active members; void if the vote is dated after the message (ADR 0027) |
| `KeyChange(KeyChange)` | `Rotation { rotation, recovery? }`, `Revocation`, `Cancel` of a key, or (v2) `RecoveryUpdate(RecoveryCert)`: the author's newer cert, which must be its own, not dated after its message and newer than the group's (`StaleRecoveryCert`); a change's authority is judged by the cert that counted at the change's `created_at` | rotation/revocation: the authority has power over the key in this group (registered recovery key; a majority (≥ 3) of the chosen friends after 48 h, not cancelled; guardian; or the key itself), ranked `Device` < `Friends` < `Words` = `RecoveryKey` = `Parent` (ADR 0069); posted by an active member or the new key (ADR 0023) |
| `KeyChange(WordsSeen(of))` (v3, ADR 0069, K220) | `of`: the author and message number of a words move entry in the group | the move `of` is stored and in the author's causal past; the author is an active member and not the move's old or new key | None by itself. It is the sighting that starts the 48 hours for `WordsApply`. |
| `KeyChange(WordsApply(of))` (v3, ADR 0069, K220) | `of`: the words move entry | the move `of` is stored and in the author's causal past (a `Rotation` with `Words`, kept as `AwaitingApply`); the author is an active member and not the move's old or new key; a `WordsSeen` of `of` by another member that is not the old or new key, applied, in the causal past, and sent at least 48 h (`SOCIAL_RECOVERY_DELAY_SECS`) before this entry's `sent_at`; the old key's cancel (`KeyChangeCancel`, `created_at` no later than the move's) is not ordered before this entry; the cert counted at the move's `created_at` still names `R`; the new key is not a member | the move takes effect: the old key moves to the new one (rank 2), as a `Words` rotation |
| `Revoke(GroupRevocation)` | carries a `ContactRevocation`, `ApprovalRevocation` or `GuardianshipEnd` into the group | record valid; parent records only from a guardian of the child (`GuardianCert` anywhere in the log) |

## Authority (key rotation and revocation)

| Authority | Signers | Shape | Delay |
|---|---|---|---|
| `Device` | the key itself | — | none |
| `RecoveryKey(k)` | `k` | `k` is not the old/new key | none |
| `Friends([k…])` | each `k`, in list order | ≥ 3 keys, strictly increasing, none is the old/new key | 48 h (the old key can cancel; 1.5); the rules also ask that the keys are chosen friends in the key's recovery cert and number at least `recovery_friends_needed(chosen)`: a majority of the chosen, at least 3 (K70, ADR 0050) |
| `Words(r)` (v3, ADR 0069, K220) | `r`, the recovery key of the key's words cert (one with chosen friends) | Not applied by the `Rotation` entry itself: the entry is kept with no effect (`AwaitingApply`) until a `WordsApply` (below) applies it. The cert counted at `created_at` names `r` as its recovery key, checked when applied. | Waits for a `WordsApply`; never carried into a new group (as `Friends`); a words revocation has no group path (`NoAuthority`) |
| `Parent(k)` | `k` | `k` is not the old/new key | none |

## Still to come
| Record | Signed by | Purpose | When |
|---|---|---|---|
| ~~`MovedNotice`~~ | — | replaced, without a new record, by the moved **card** in the directory (ADR 0047): existing `EndpointCert`, `DeviceKeys` and a `RecoveryCert` signed by the recovery key, sealed; read only by `firl-node` | done in 2.5 |

## Relay notes (ADR 0043; not consensus-critical)
`DirectBody::Relay(RelayNote)` (the fourth body, tag 3) goes between two
contacts, never into a group log. Added without a version change: a phone
that doesn't know it acks the `Direct` and drops it.

| `RelayNote` | fields | meaning |
|---|---|---|
| `Ask` | | "will you hold my mail?"; the receiver's owner decides |
| `Answer` | `key: Option<[u8; 32]>` | yes, with the holder's X25519 mailbox key; `None`: no, or no longer. Counts only as an answer to an `Ask` |
| `Stop` | | the one who asked doesn't need it any more |
| `Mailbox` | `MailboxList { revision, key, holders }` | where to leave mail for the sender of the note: their X25519 mailbox key and at most 3 `Holder { id, key }`, none twice and not the owner. Only a higher `revision` replaces the last one |
