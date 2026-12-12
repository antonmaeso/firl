# Records

**Status:** implemented in `firl-protocol::records` (roadmap 1.3; ADRs 0020, 0021, 0022). Applying them in a group is `firl-rules` (1.4, ADR 0022); `MovedNotice` comes with 1.5.

Every record carries a signed `version` and travels as a frame of its kind
(`wire-format.md`). Each record's `verify` checks **only itself** (version
supported, shape, signatures). Whether it applies (is the signer a member? a
guardian? is this the registered recovery key?) is a rule.

Times are unix seconds, claimed by the signer.

| Kind | Record | Fields (signed) | Signed by | Self-check also requires | Time behaviour |
|---|---|---|---|---|---|
| 1 | `MetCert` | `CertBody { version, a, b, nonce_a, nonce_b, met_at }` | both people | `a < b` | — |
| 2 | `GuardianCert` | `GuardianBody { version, parent, child, created_at, ends_at? }` | parent + child | `parent ≠ child`; `ends_at > created_at` | inactive from `ends_at` (`is_active_at`) |
| 3 | `Approval` | `version, parent, child, contact, created_at` | parent | — | cancelled by a later-or-equal `ApprovalRevocation` |
| 4 | `Message` (`Envelope`) | `version, group, author, seq, deps, sent_at, body` | author | — (`firl-rules` refuses `deps` naming the author) | `sent_at` is the time rules use for this message |
| 5 | `KeyRotation` | `RotationBody { version, old, new, created_at, authority }` | each authority key, then `new` | `old ≠ new`; `new` a valid key; authority shape (below) | effective at `created_at` (+ 48 h for `Friends`) |
| 6 | `KeyRevocation` | `RevocationBody { version, key, created_at, authority }` | each authority key | authority shape | effective at `created_at` (+ 48 h for `Friends`) |
| 7 | `ContactRevocation` (unfriend) | `version, by, other, created_at` | `by` | `by ≠ other` | cancels MetCerts between them with `met_at ≤ created_at` |
| 8 | `ApprovalRevocation` | `version, parent, child, contact, created_at` | parent | `child ≠ contact` | cancels approvals of that child+contact (from **any** parent) with `created_at ≤` its own |
| 9 | `GuardianshipEnd` | `version, parent, child, created_at` | parent | `parent ≠ child` | ends that parent's links to the child created at or before it |
| 10 | `RemovalVote` | `version, group, voter, target, created_at` | voter | `voter ≠ target` (to leave, just leave) | live from `created_at` for 7 days (`is_live_at`) |

## Group messages (`Body`)
A message's `seq` counts from 1 per author per group. `deps` is what the
author had seen from **other** authors (highest `seq` per author); with the
author's own `seq - 1` it fixes the message's place in causal order
(ADR 0022).

| Body | Meaning | Applied when (firl-rules) |
|---|---|---|
| `Create { name, salt, members, certs, guardians, approvals }` | starts the group; id = `GroupId::derive(author, salt, name)` | first in order, `seq` 1, id matches, `members` sorted, unique, include the author; all policies pass |
| `Text(s)` | chat | author active |
| `Add { member, certs, guardians, approvals }` | adds `member` with proof they met everyone | author active, member not active, policies pass against all revocations the add hadn't been seen by |
| `Leave` | author leaves | author active |
| `Seen` | no content: acknowledges what the author has seen (`deps`), so membership changes can become final | author active |
| `Vote(RemovalVote)` | vote to remove `target` | author active and is the voter, right group, target active; removes when live votes > half the other active members |
| `Revoke(GroupRevocation)` | carries a `ContactRevocation`, `ApprovalRevocation` or `GuardianshipEnd` into the group | record valid; parent records only from a guardian of the child (`GuardianCert` anywhere in the log) |

## Authority (key rotation and revocation)

| Authority | Signers | Shape | Delay |
|---|---|---|---|
| `Device` | the key itself | — | none |
| `RecoveryKey(k)` | `k` | `k` is not the old/new key | none |
| `Friends([k…])` | each `k`, in list order | ≥ 3 keys, strictly increasing, none is the old/new key | 48 h (the old key can cancel; 1.5) |
| `Parent(k)` | `k` | `k` is not the old/new key | none |

## Still to come
| Record | Signed by | Purpose | When |
|---|---|---|---|
| `MovedNotice` | recovery key | "how to reach me now" after recovery | 1.5 / 2.5 |
| rotation cancel | old key | stops a pending friends rotation | 1.5 |
