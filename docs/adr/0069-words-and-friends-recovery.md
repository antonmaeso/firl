# ADR 0069: Recovery with words and friends (blinded shares, 48-hour wait)

- **Status:** accepted by the user on 2026-12-22 ("update and implement the feature"). Implementation pending; see the trial below.
- **Date:** 2026-12-22
- **Consensus-critical:** yes (a new authority with a 48-hour wait; protocol version 3)
- **Design:** https://claude.ai/artifact/Cu6AJFjqrYn1RPGcUQHJFK (the full analysis; this ADR is the decision record)

## Context
ADR 0063 (Three Amigos recovery) moves a key after friends vouch in person. Its words path (ADR 0008, 24 words) moves a key with no wait. Friends who share the words could move an account at once, and the words are a single point of failure. The user wants words plus friends, with the 48-hour wait for every move.

## Decision
1. **Words are required.** Recovery needs the words and K friends' phones. The user chose 6 words (66 bits); 3 to 10 allowed.
2. **Friends.** The user chooses N = 3 to 5 friends; K = recovery_friends_needed(N) (ADR 0050), which is 3 for N = 3 to 5. Default N = 5.
3. **Shares are blinded.** The recovery secret s is split with Shamir (K of N). Each friend's phone holds a masked share: share_i XOR mask_i, mask_i = KDF(words, x(k_i * P), i), where P = hash-to-curve(words, salt) on P-256, and k_i is a non-exportable key in that friend's Keystore, used with per-use unlock. The phone blinds P with r_i and removes the blind (lift x to a point, multiply by r_i^-1), so no friend sees the words or P. Masked shares are uniform. There are no commitments: the only check is s * G = R from the RecoveryCert.
4. **Enrollment.** Friends are enrolled one at a time, at separate meetings. Recovery works once 3 are enrolled. While enrollment is open, the phone stores s and the polynomial encrypted under a key derived from the words and salt, behind a per-use Keystore unlock. Enrollment ends when 5 friends are enrolled, or the person chooses to finish with 3 or more. Proposed backstop: 30 days (to confirm). Then the phone erases s and the polynomial.
5. **Moves.** The words path signs a KeyRotation with a new authority (friends plus words). It takes effect 48 hours after it is posted, unless the old key cancels, as for Friends moves (ADR 0063, part 6). Its rank is above Friends and below RecoveryKey, as today.
6. **Changing friends** is a new setup (new s, new R). The RecoveryCert update takes effect after 48 hours (ADR 0063, part 6).
7. **Protocol version 3.** The new authority changes the record encoding, so every phone must update together.
8. **The 24-word RecoveryKey path is removed** in protocol 3 (user decision, 2026-12-22). The words path is the only recovery. About 35 files across core and app change.

## Alternatives considered
- Keep s on the phone for good: a thief with an unlocked phone would then hold the recovery key. Rejected.
- Keep the 24-word path as the fast route: rejected by the user for the wait it lacks.
- Commitments to check shares: rejected. A friend could then test guesses alone.
- HMAC over a hash of the words: rejected. A friend learns H(words) and can test guesses offline.

## Trial (before acceptance of implementation)
On three Android phones, with at least two models (StrongBox and TEE):
1. ECDH with a per-operation unlock key works on StrongBox and on TEE; the output is x-only as assumed; off-curve points are refused or checked by the app.
2. The key cannot be exported; the operation fails without a fresh unlock; no unlock timeout is accepted.
3. A friend who resets or changes phone loses the key; the app asks for a new setup.
Keystore has no failed-attempt limit that the pages read describe; the unlock is the only limit (unverified).

## Consequences
- Good: no single holder of the words can move the account; friends cannot test guesses alone; a move takes 48 hours and can be cancelled.
- Bad: a new authority and protocol 3; enrollment needs the words at each friend's meeting; a former friend keeps an old share until the RecoveryCert update takes effect.
- Needs an outside cryptography review before any release (recommended; not yet done).

## Affected modules
firl-protocol (records, version 3), firl-rules (authority, wait, cancel), firl-node (enrollment, recovery), firl-ffi, Android screens (enrollment, recovery, "no recovery until 3 friends").

## FFI surface (stubs, 2026-12-22)
The Android thread builds against these, in `core/crates/firl-ffi/src/words_recovery.rs`. Every command returns `Failed` ("not built yet") and every query returns "not set up" until the core lands. Shapes may gain fields; meanings may not change without a note here.

- `FriendKey` (app implements; second hardware port, non-blocking): `create_keys()`, `public_key()`, `start_op(request_id, KeyOp)`; `KeyOp::Agree(point)` = x-coordinate of `k * point`, `KeyOp::Hmac(input)` = HMAC under the owner's key; both after a per-use unlock. The app answers with `finish_key_op(KeyOpResult)`.
- Owner: `set_words_shape(WordsShape)`, `begin_words_setup()` → words once, `enrol_friend(contact, words)`, `finish_enrolment()`, `words_status()`, `recover_with_words(words)`, `check_secret_words(words, wanted)`.
- Friend: `attach_friend_key(FriendKey)`, `share_requests()`, `answer_share_request(id)` (starts the agree op; returns at once), `finish_key_op(result)`, `decline_share_request(id)`.
- Dev only (ADR 0066): `set_dev_friends_needed(n)`.

Points for the reviewer:
1. Key operations never block the core. `start_op` returns at once; the app reports with `finish_key_op`. Requests time out and a repeat is safe (coordinator's call, 2026-12-22). The app calls `answer_share_request` only after the person asked for help.
2. The owner's phone encrypts the secret under HKDF of a chip HMAC over Argon2id(words, salt), so each guess needs an unlock even at 3 words. Decided by the coordinator (2026-12-22) as a design call; if the phone check shows the HMAC with a per-use unlock doesn't work, the fallback is another keyed chip operation with the same property. Words' hash only goes to the owner's own chip, never to a friend.
