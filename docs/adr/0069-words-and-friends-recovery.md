# ADR 0069: Recovery with words and friends (blinded shares, 48-hour wait)

- **Status:** accepted by the user on 2026-12-22 (K220 majority rule approved by the user on 2026-12-23; protocol version 4) ("update and implement the feature"). Group wait built on branch words-group-wait (K220); the phone trial is still to do; see below.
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
5. **Moves.** The words path signs a KeyRotation with a new authority (friends plus words). A contact counts the 48 hours from when it first sees the move, not from the date in it (so a backdated move gains nothing; the false-date gap closed by the 17:25 UTC card). A contact that hasn't heard from the moved member for 3 days looks up the move only after that silence (SILENT_SECS), so it may take up to 3 days to look, plus the 48 hours. The old key's cancel stops the move while it is pending, as for Friends moves (ADR 0063, part 6). Its rank is above Friends and below RecoveryKey, as today. In group chats the wait also needs another member's sighting; that rule is under review (K220).
6. **Changing friends** is a new setup (new s, new R). The RecoveryCert update takes effect after 48 hours (ADR 0063, part 6).
7. **Protocol version 3.** The new authority changes the record encoding, so every phone must update together.
8. **The 24-word RecoveryKey path is removed** in protocol 3 (user decision, 2026-12-22). The words path is the only recovery. About 35 files across core and app change. On 2026-12-23 the app also stopped offering ADR 0063's vouching, which needs no words; the core keeps it so old group logs still read.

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
- Owner: `set_words_shape(WordsShape)`, `begin_words_setup()` → words once, `enrol_friend(contact, words)`, `finish_enrolment()`, `words_status()`, `check_secret_words(words, wanted)`.
- Recovery on a new phone (recovery mode, 2026-12-22): `start_words_recovery(words)` (kept sealed under a chip key, erased on finish or cancel), `words_recovery_status()` (`found` of `needed`, no names), `ask_friend_for_recovery(contact)` (one friend at a time; `Waiting` or `Found`; the saved answer survives restarts), `finish_words_recovery()` (rebuilds, checks against R, signs the move), `cancel_words_recovery()`. The earlier all-at-once `recover_with_words` is replaced.
- Friend: `attach_friend_key(FriendKey)`, `share_requests()`, `answer_share_request(id)` (starts the agree op; returns at once), `finish_key_op(result)`, `decline_share_request(id)`. A recovery request is answered only while the help screen is open (`open_help(until)` to be added).
- Dev only (ADR 0066): `set_dev_friends_needed(n)`.

Points for the reviewer:
1. Key operations never block the core. `start_op` returns at once; the app reports with `finish_key_op`. Requests time out and a repeat is safe (coordinator's call, 2026-12-22). The app calls `answer_share_request` only after the person asked for help.
2. The owner's phone encrypts the secret under HKDF of a chip HMAC over Argon2id(words, salt), so each guess needs an unlock even at 3 words. Decided by the coordinator (2026-12-22) as a design call; if the phone check shows the HMAC with a per-use unlock doesn't work, the fallback is another keyed chip operation with the same property. Words' hash only goes to the owner's own chip, never to a friend.

## Recovery mode (2026-12-22, from ant's mockups)
- Friends are met at separate times, possibly days apart. The new phone keeps its progress (the words sealed under a chip key, and each saved answer) until three answers are in, then finishes or is cancelled. A saved answer is useless without the words.
- A wrong word is found only when the rebuilt secret doesn't match R. Correcting it needs new answers from the friends (a new meeting each), because the saved answers are for the words given. A corrected word can't be checked against the saved answers without a chip answer for it, which would be the guessing oracle the design forbids. So the screens say "meet your friends again".
- The new phone learns R without the old phone: each friend keeps a copy of the RecoveryCert signed by the old key, and hands it over when it meets the person. The phone checks the signature, and that every copy names the same old key and R. If they differ, it reports that and doesn't pick one.

## Privacy (open for ant's decision, recorded 2026-12-22)
- Today's RecoveryCert lists the friends' keys (`friends[]`), shared with every contact (ADR 0023) and handed over by the first friend (ADR 0063). Friends who know each other, or contacts, can learn who the others are.
- Decided by the coordinator's reading of ant's words (2026-12-22: "best if they don't know each other"): a words cert names only R and carries no friends list. Implemented: the Words authority now needs only the cert's R; the words cert is `RecoveryCert { recovery: R, friends: [] }`. The Words authority then needs only that R signed the move: s, and so R, can't be rebuilt without K friends and the words, so the friends list isn't needed for the proof. Friends' copies of the cert carry no names. If the friends list is needed for another check, that check comes back to ant.
- What stays visible: the cert's R (public, as now); the number of friends is not in the cert; each friend sees only its own index and that a setup exists. A friend can't see the other friends.
- The new phone learns the friends from the person (their memory) and each friend's phone says that it holds a piece when they meet. Nothing encrypted under the words alone lists the friends, since that would let one friend test guesses offline.

## Exchange: an alternative under review (proposed, not built)
- The coordinator's check found that Android may bind an unlock to a key agreement only from a later release (their source was an API diff for a beta, so this is not yet confirmed). Until the phones confirm, the exchange sits behind one trait, with the ECDH version built and the RSA version proposed.
- Proposed RSA version: each friend's chip holds an RSA-2048 key for raw private-key operations only, with an unlock per use. The phone computes h = a full-domain hash of (words, salt, friend's public key), sends h·r^e mod N, and divides the answer by r to get h^d mod N. mask_i = KDF(words, h^d, i). The phone checks each answer against the friend's public key, so it can tell which friend answered wrongly; the check is local and nothing from it is stored or sent.
- Conditions before any RSA code: the friend's public key bound to that friend and shown to come from a real chip; e fixed at 65537; the key used for nothing else; the friend's phone refuses values outside the range. The full-domain hash stops multiplicative combinations of answers from forging an answer for a guess. Without attestation of the key, a specially made modulus could leak information about h, so that binding is required.
- Status: proposed. The phone check decides between the two.

## Hold step: what a new phone learns before its first ask (2026-12-22)

A new phone needs the owner key, the salt, K and R before it can blind the
words (the point depends on the salt). It learns them from friends, with
`Packet::WordsHoldAsk` / `Packet::WordsHoldAnswer`:

1. **One owner only.** The friend picks, on its help screen, whom it is
   helping. The answer covers that owner alone. If nothing is picked, or
   nothing is held for that owner, the friend refuses and names no other owner.
2. **No share in the hold answer.** It carries the owner key, salt, K and R.
   The masked share goes out only with the answer to a blinded ask, after the
   friend's unlock.
3. **Only in a meeting with a contact, while the help screen is open.** The
   node refuses otherwise. The transport must only deliver it on the
   authenticated in-person session.
4. **Unproven.** One friend could lie. Each answer is kept per friend. Answers
   for the same owner must agree on salt, K and R; a disagreeing answer is not
   kept and the disagreement is reported. The person carries on with friends
   whose answers agree; a friend whose copy differs must be met again.
   Blinded asks go only to friends whose facts agree with the recovery.
   K must be 3 or more in release builds (dev builds allow 1 or more) and at
   most 5.

The friend's copy (`WordsShareCopy`) now carries K and R, so the hold answer
is read from what the friend stored at enrolment. The signed RecoveryCert
itself is not copied yet (the copy carries R, K and the salt, which is what
the new phone needs). Tests: `a_friend_holding_for_two_owners_names_only_the_one_picked`,
`a_closed_help_screen_gives_no_hold_and_no_share`,
`a_lying_friend_is_not_combined_and_the_disagreement_is_reported`,
`k_below_the_minimum_or_above_five_is_refused` (crates/firl-node/tests/words.rs).

Still open: sealed progress, the signed move after the check, the FFI wiring.

## The recovery steps run inside a confirmed meeting (2026-12-22)

The hold step (`Packet::WordsHoldAsk`) and the blinded ask
(`Packet::WordsAsk` with `Recover`) are no longer packets a remote contact
can send. They travel inside a meeting, as one more step after both people
have confirmed.

What was added to firl-meet (the accepted ADR 0045 handshake is unchanged:
same messages, emoji comparison, confirm and MetCert; a normal meeting closes
as before):

- `Inner::Words(Vec<u8>)`: one more variant on the confirm channel, sealed
  like the others. It carries an encoded words request or its answer; the
  node decodes it. Nothing else in `Inner` or `Msg` changed.
- The channel is used only after both have confirmed. The window for the
  words step starts at that confirmation and lasts `WORDS_WINDOW_SECS`
  (5 minutes). The friend has that time to pick whom it helps and to unlock.

Node rules (firl-node, `meeting.rs`):

- A words request is answered only on a confirmed meeting, from the other
  phone of that meeting, within the window. Only the hold step and the
  recovery ask are answered; anything else is refused.
- When the window passes, the meeting's keys are dropped. `words_meeting_end`
  drops them when a step ends. A failed or cancelled step leaves no state
  behind except the facts already kept, which are unproven and per friend.
- `handle()` refuses `WordsHoldAsk` and recovery `WordsAsk` from any ordinary
  session. The enrolment ask (`WordsAsk` with `Enrol`) still goes through
  `handle()`, as the owner's setup did before; it is only reachable from a
  contact and only for that contact's own share.

Tests (crates/firl-node/tests/words.rs): three of five through meetings;
a closed help screen refused; a remote contact refused outside a meeting;
the window closes five minutes after confirmation; the keys are dropped
when the step ends; a lying friend and K out of range are still refused.

Open for the joint review: the Bluetooth meeting is a meeting too, and uses
the same channel, so the same rules apply to it; the dev paste path has no
channel and can't carry these steps.

## The 48-hour wait for a words move in a group: another member starts the clock (built, K220)

ant chose "another member starts the clock" (proposal d). It covers words
moves only; Friends moves are unchanged. Contacts and the old phone already
count from when they first saw the move (`words_seen`). Groups now do the
same with entries in the log.

A words move is signed by R and the new key only, so its `created_at` can be
backdated. A group must not trust it. The rules now work like this:

- **The move entry** (`KeyChange::Rotation` with `Words`) is kept with no effect
  (`Reject::AwaitingApply`). It is stored, so every phone has the same log.
- **`KeyChange::WordsSeen(of)`**: a member who is not the old or new key says
  it has seen the move `of`. It changes nothing by itself. Honest phones post
  it once, when they first see the move (their own clock, never `created_at`).
- **`KeyChange::WordsApply(of)`**: applies the move. The applier must be a
  member who is not the old or new key. A `WordsSeen` of `of` by another
  member (not the old or new key) must be in the applier's causal past, sent
  at least 48 hours (`SOCIAL_RECOVERY_DELAY_SECS`) before the applier's
  `sent_at`. K220 (approved by the user on 2026-12-23): more than half of the
  other members (members other than the old key) must have sighted the move
  this way, so in a three-member chat both other members must sight it, and in
  a five-member chat three of the four must. The old key's cancel stops it when
  it is ordered before the apply, and a cancel by the old key dated inside the
  wait (from the sighting up to the apply) stops it even when the apply does not
  cite it. The old key cannot sight its own move.
  The cert counted at the move's `created_at` must still name `R`.
- **Honest phones** (`firl-node` `tick`, and the simulator's `tick`): post their
  own `WordsSeen` for each waiting move, and post `WordsApply` 48 hours after
  that sighting, unless a cancel is stored. They never rely on someone else's
  sighting, so a late or dated one from another phone doesn't matter.
- **Create and Add** can't carry words moves (`carried_rank` returns `None`), so
  the words path only runs through the entries above.
- **Versions 1 and 2**: the words path is new in version 3, and nothing before
  it had a `Words` move, so logs from versions 1 and 2 replay as before. The
  existing replay tests pass unchanged.

### Limit: colluding members can shorten the wait (accepted, reduced by K220)

The rules bound `sent_at` only from below: an entry can't be dated before the
entries it had seen (its floor, K2, ADR 0027). Nothing bounds it from above
against the real time. So a member who posts a sighting can set its `sent_at`
to the floor, which is the move's own claimed time. With the K220 majority
rule, one such member is no longer enough in a chat of three or more: more than
half of the other members must collude. (Before K220, one member could do it.) Honest phones never do it: each sights the
move at its own clock. A thief who has only the words can't post a group
entry, because only a member's key can author one, so the thief alone can't
use it. The `colluding_member_can_date_its_sighting_back_to_the_floor` test
pins this limit. Recorded as K220 in known-issues.md.

### Accepted hole: the apply counts only the members it knows (K228)

The user chose on 2026-12-23 to leave this hole and record it (the K220 rule was approved before the hole was known). A dishonest member can apply with one sighting when the apply doesn't cite a later member's Add. Counting concurrent Adds (probe k220-concurrent-probe) closes the late-join case but lets two backdated concurrent Adds undo a finished recovery, so it was not taken. Members who left before the move are left out.

### Open: an old-key cancel after a finished recovery (K227)

A forged cancel from the old key, dated after the move has already applied,
is accepted and removes the new key. This is true for the words path and for
the Friends move already on main (ADR 0063). The rules cannot tell it from a
real cancel, and no fix found so far depends only on the rules: holding the
apply until the wait ends everywhere needs a shared time, and requiring the
old phone's cancel to be cited depends on message order. Not fixed in this ADR.

### Other options considered

- Starting the clock at the move's own `sent_at` (the honest relayer's time):
  it's the same as the sighting for a single relayer. It was not chosen because
  a `WordsSeen` from each honest member is clearer and needs no extra rule.
- A fixed trusted clock in the rules: not possible, since the replay can't read
  the real time.

## Exchange kind RSA (2026-12-22, built in firl-crypto)

Why: Android binds a per-use unlock to a key agreement only on Android 17
(API 37), which about 1% of phones ran on 1 October 2026. A 2024 measurement
(DroidCCT, arXiv 2601.11745) found Keystore ECDH failing on many phones that
claim it, and RSA decryption failing far less. So the friends' step uses RSA-2048.
iPhone's secure chip does P-256, so an ECDH kind is kept in the code for it
later, and isn't offered on Android.

What is built (firl-crypto `rsa_exchange`): `h = FDH(words, salt, n)` (384
bytes, bound to the friend's key), a blinding `m = h * r^e mod n` with a fresh
`r`, the check `y^e == m` on the friend's answer, the unblinding
`x = y * r^-1 = h^d mod n`, and `mask_rsa(words, x, i)`. Only public
operations run in the library; the friend's `y = m^d mod n` runs on the
chip, and in tests with a fixed test key. Refused: an even modulus, a modulus
not 2048 bits, an exponent other than 65537, an answer not below `n`, and an
answer that doesn't check. A pinned vector guards the point and the mask.

Dependency: `crypto-bigint` 0.7 (alloc) as a normal dependency of firl-crypto,
already in the lock. No `rsa` crate in the library.

Not yet proven, to test on the three phones: raw (unpadded) decryption in the
Keystore, on StrongBox and on TEE; that the output is the full 256 bytes; and
that a friend's key is bound to that friend by attestation. Not yet done in
core: the share record doesn't store the exchange kind yet, and the FFI does
not expose the exchange.

## Exchange kind on the wire (part 1 of the RSA wiring, 2026-12-22)

`WordsAsk` and `WordsAnswer` carry an `ExchangeKind` (`Ecdh` or `Rsa`), a
variable-length `point` and `answer`, and a `WordsShareCopy` records the kind it
was made with. Only ECDH is answered so far: a friend refuses an RSA ask, and an
owner refuses an answer whose kind or length (32 bytes for ECDH) doesn't match.
The RSA exchange itself (node side and the friend's chip) is part 2. Nothing has
shipped on these packets, so no protocol version is bumped here; protocol 3 is
the version that carries them.

## Key packets for RSA (part 2 records, 2026-12-22)

`WordsKeyAsk { purpose, owner }` asks a friend for its RSA public modulus for
the owner; `WordsKey { n, attestation }` answers with the 256-byte modulus (e
is 65537) and the attestation chain made with the key. The owner's phone
checks the chain before it blinds anything, with the challenge binding the
friend's identity key, the old key and the salt. Dev builds skip that check, as
for identity keys; dev builds therefore don't have this protection. The check
itself and the node side are the next steps; the records are in place and
tested for round trip.

## Friend side of the RSA key (part 2a, 2026-12-22)

A friend stores the RSA public key it made for each owner, with its
attestation chain (`WordsState.friend_keys`, public, no secret). `WordsKeyAsk`
is answered with `WordsKey` under the same gates as a blinded ask: enrolment
only for a contact who is the owner; recovery only in a meeting, while the help
screen is open for a share the phone holds (`handle()` refuses recovery key asks
outside a meeting). A modulus that isn't a 2048-bit odd number with e = 65537 is
refused and not stored. Not yet: the chip makes the key and does the RSA
decryption (FFI), and the owner's side and the attestation check (parts 2b to 3).

## Friend side of the RSA ask (part 2b, 2026-12-22)

A blinded RSA ask (`WordsAsk` with `kind: Rsa`) is accepted when the friend holds
a key for that owner and `m` is in range (`rsa_exchange::check_message`: 256
bytes, at least 2, below `n`); otherwise it's refused. The chip's decryption is
`y = m^d mod n` (`Node::words_rsa_request` gives `m` and `n`, the chip answers,
`words_rsa_done` keeps the `WordsAnswer`). The software stand-in for the chip
(`rsa_exchange::software_chip`) exists only behind the `software-chip` feature,
enabled for tests. The owner's RSA enrolment (2c) is next.

## Owner side of the RSA enrolment (part 2b-owner, 2026-12-22)

The exchange is chosen **per friend**, at enrolment (`words_enrol_start(friend,
words, kind, chip)`), and stored with that friend's share (`EnrolledFriend.kind`;
older records are ECDH). There is no setup-wide kind: a setup can mix ECDH and
RSA friends. A release build refuses ECDH (`kind_allowed`): RSA only, so a friend
can't force the other kind; dev builds accept both. An RSA enrolment asks for the friend's key first
(`WordsKeyAsk`), checks it (modulus, then attestation), blinds the words-and-salt
point with a fresh `r`, asks with the message `m`, checks the friend's answer
(`y^e == m`), unblinds to `h^d`, and sends the share masked with
`mask_rsa(words, x, index)`, stored with kind RSA. The attestation check is
**not built yet** (part 3): `check_friend_attestation` refuses every key in a
release build and accepts it only in dev builds, so an RSA enrolment can't finish
in a release build until part 3 lands. Dev builds skip the check, as for identity
keys; that means dev builds don't have this protection. Recovery with RSA (part
2c) is next.

## Recovery with RSA (part 2c, 2026-12-22)

The hold answer says the exchange of that friend's share (`WordsHoldAnswer.kind`).
It is kept per friend (`hold_kind`), not in the agreed facts, so a setup with
mixed exchanges recovers (tested with one ECDH and two RSA friends in
`a_setup_with_mixed_exchanges_rebuilds_the_secret_and_the_check_passes`). An RSA recovery
asks each friend for its key first (`WordsKeyAsk`, in a meeting), checks it
(modulus, attestation: a stub, see part 3), blinds with a fresh `r`, sends `m`,
checks the answer (`y^e == m`), unblinds, and unmasks the share with
`mask_rsa(words, x, index)`. The copy's index, salt, K and R must fit the agreed
facts; the kind comes from that friend's hold answer. The rebuilt secret is checked against R
(`words_recovery_check`), so a wrong share is found. Pending RSA asks are kept in
memory only, so after a restart the key is asked again. Tested with three of five
software friends (`three_of_five_rsa_friends_rebuild_the_secret_and_the_check_passes`).

## Attestation of a friend's RSA key (part 3, 2026-12-22)

Built in `firl-attest` as `verify_rsa_decrypt`, and checked by the owner (at
enrolment and at recovery) before any blinded value is made with the key, so
none leaves the owner's phone for an unattested key. The check reuses the
identity keys' chain code (chain signatures, roots, dates as of creation,
revocation, the attestation only in the leaf, version 3 or later, secure
hardware, locked and verified OS, the app). For the RSA key it also requires:

- the leaf's key is the offered modulus and exponent, with e = 65537 and
  2048 bits;
- decryption only, no padding (`WrongUse` otherwise);
- no validity window (`TimeWindow`);
- the owner's unlock for each use (`NoUserAuth` otherwise), on every phone.
  A friend's phone must be Android 11 or later: an Android 9 or 10 phone can't
  keep a recovery piece for anyone, whatever its fingerprint (decided
  2026-12-22). An owner on Android 9 or 10 can still set up their own recovery
  if the phone has a strong fingerprint. The friend's phone refuses at meeting
  start, and the owner is told "Choose another friend". No unlock window is
  used anywhere.
- challenge: `firl_crypto::rsa_exchange::key_challenge(friend, owner, salt)`,
  a hash of the label, the friend's identity key, the owner's identity key
  and the setup's salt.

Tests: 12 chain tests in `firl-attest` (accepted; software; wrong challenge;
sign or padded use; wrong size or exponent; no unlock; window; unlock windows
on Android 9, 10 and 11; another modulus; unknown root; missing or identity
proof). `firl-crypto` tests the challenge. Dates are judged as of the key's
creation, as for identity keys (PR 101).

**Release gate.** `check_friend_attestation` skips the check only in dev builds
(as for identity keys). Every other build calls `attest_friend_key`, which
refuses every key when the app has set no policy (`Node::words_set_attestation`)
or when the build has no `host` feature. A unit test checks that a modulus with
65537 dividing (p - 1) is refused without a policy (the case where e divides
the totient). That test is not a real key: the refusal comes from the missing
attestation whatever the modulus looks like.

**Open, to decide with the Android part (e).** The challenge includes the
setup's salt, but a friend's key is stored before the setup (the tests store
it first). A key made before the setup can't carry the salt. Options: the friend's
phone makes the key when the owner's enrolment asks for it, with the salt sent
in the key ask (a packet change), or the challenge drops the salt. Not decided;
the current code follows the coordinator's spec (salt in the challenge).

## Salt in the enrolment key ask (part 3, step 1, 2026-12-22)

Per the coordinator's decision: `WordsKeyAsk` carries the setup's 16-byte salt
at enrolment (empty at recovery, where the friend returns the stored key), so a
friend's key belongs to one setup. The friend refuses an enrolment ask whose
salt isn't 16 bytes. Making the key for that salt on the friend's phone, the
owner's wait and retry in the meeting, and deleting the old key after a new
enrolment finishes are step 2 (not yet built). Until then the stored key answers
any enrolment ask with a valid salt.

## The friend makes its key for each setup (part 3, step 2, 2026-12-22)

An enrolment ask (`WordsKeyAsk` with the setup's 16-byte salt) is answered with
the stored key only if that key was made for the same salt. Otherwise the friend
queues a key to make (`Node::words_key_makes`: the id and the challenge
`key_challenge(friend, owner, salt)`) and answers `WordsPending`; the owner waits
and asks again. The app makes the key with that challenge and reports it with
`Node::words_key_made(id, n, attestation)`, which checks the modulus and stores
the key with its salt. The key it replaces is kept in `retired_keys` until the new
setup's share is stored on this phone (`WordsStore` with the same salt), then
deleted. The rule is per friend, as the share is. A failed make is reported with
`words_key_make_failed`.

Tests: an enrolment ask waits while the key is made, the owner's enrolment waits
on `WordsPending`, a bad modulus is refused and nothing is stored, an unknown
request is refused, and a new setup's ask is not answered with the old key
(`a_friend_makes_a_new_key_for_each_setup_and_refuses_a_bad_one`). The deletion of
the retired key on `WordsStore` is not covered by a test yet.

## FFI calls for the setup (part 3, step 3, 2026-12-22)

Built in `firl-ffi/src/words_recovery.rs`, tested by `tests/enrolment.rs` with
software keys (dev build): `set_words_shape` (3 to 5 friends, 3 to 10 words; the
shape is kept in memory for this session, not saved yet), `begin_words_setup`
(needs a friend key attached; starts the owner's chip seal), `enrol_friend`
(RSA; waits for the owner's chip, then steps the enrolment until the friend has
answered; a timeout says the friend's phone is making its key or hasn't answered),
`finish_enrolment` (needs K friends; ends by itself at N), `words_status`,
`words_key_challenge` and `start_friend_key_makes`, with `KeyOp::RsaDecrypt`
(the friend's answer) and `KeyOp::MakeRsa` (the key, output: modulus then
attestation). The new phone's recovery calls are still stubs.

**Not covered:** the release path end to end (attestation of the friend's key
and the e-divides-φ(n) refusal in a release build), the friend's phone making a
key on a real device, and the retired-key deletion on `WordsStore` (see step 2).
The joint review should cover these.

## Key ids, key deletion and the new phone's recovery (2026-12-22)

- Every friend key made for a setup has an opaque id: `firl_crypto::rsa_exchange::key_id`,
  a hash of the attestation challenge with its own label. The app names its
  Keystore key with it. `KeyOp::MakeRsa` and `KeyOp::RsaDecrypt` carry the `key_id`,
  so one owner's old and new keys can both exist on a phone, and two owners' keys
  never mix.
- A replaced key is queued for deletion (`Node::words_keys_to_delete`) once the new
  setup's share is stored on this phone. The app runs `KeyOp::DeleteRsa` for it
  (`start_friend_key_deletes`) and the node drops it from the queue when the app
  reports it deleted. A key superseded before its share arrived is queued at once.
  Tests: a friend keeps a separate key for each owner; an owner's old key is deleted
  only after the new share is stored.
- The new phone's recovery calls are built: `start_words_recovery`,
  `recovery_hold_in_meeting`, `ask_friend_for_recovery` (only to the friend this
  phone is confirmed with in person, else `NotAllowed`), `words_recovery_status`,
  `finish_words_recovery`, `save_words_recovery`, `resume_words_recovery`,
  `cancel_words_recovery`. Test `a_new_phone_recovers_with_three_of_five_friends`
  (`tests/recovery_words.rs`, dev): five friends set up, a new phone recovers from
  three of them, each met by touch, and finishes.
- `start_owner_ops` is no longer in the exported block.

**Known gap:** after `finish_words_recovery` the status reads `NotStarted`, not
`Finished` (the move is signed and waits 48 hours, but nothing reports that yet).
The test asserts the current behaviour and notes it.

## Status after a words recovery, and the old phone's cancel (part 4, item 3, 2026-12-22)

- **Status.** After `finish` the new phone's recovery status reads `Finished` with the time its 48 hours end (`wait_ends_at`), and `Cancelled` once the old phone's cancel is known (same end time). The move is kept in the words state (`pending_move`) and the wait is counted from its signing time. The FFI test checks the 47 to 48 hour window.
- **Cancel in the words slot.** The old phone's cancel (`KeyChangeCancel`, K153) is now sealed for the words-move slot as well as its vouched slots, under its own key (`directory::seal_words_cancel`), so it never opens as a move or as a vouched cancel. Contacts read it in `on_vouched_lookup`, which refuses a move that a cancel names.
- **Not done yet (item 3 rest):** the new phone does not yet look at its own words slot to set `Cancelled` (`words_note_move_cancelled` exists but nothing calls it), so the app will only show `Cancelled` once that lookup is wired. Backdated-move, overwritten-slot and emptied-slot tests are not written: the contact side already counts a move from the first time it was seen (`words_effective_at`), and these tests need a sim scenario with a words cert.
- The old phone's cancel is re-sealed from `own_cancel_values` on each publish. A slot that is overwritten drops the cancel until it is published again; the driver must keep publishing it during the wait.

- **Done after review (item 3, same change).** The new phone looks at the words slot of its pending move once a day (`Driver` → `on_pending_words_found`), and marks it `Cancelled` when the old phone's cancel is there. The old phone re-publishes its cancel on every daily look for as long as it has one, not only during the 48 hours, since a contact may first see the move later.
- **The owner's words cert is the recovery cert.** When enrolment finishes (at K friends, or at five), the words cert becomes the owner's recovery cert and is handed to every contact (`publish_words_cert`). Before this, contacts never learned R, so no words move counted for them.
- **Tests** (`tests/words.rs`, sim): a backdated move counts 48 hours from first sight, not from its signing date; an overwritten slot does not restart the clock; an emptied slot shows no move and starts no clock; a cancel in the slot refuses the move, with a control that the same slot without the cancel is followed; the old phone cancels into the words slot.
- **Still open:** the republish is covered by the code path, not by a sim scenario with a slot overwritten by a writer; the status is checked daily, not on a timer.

## When the owner's cert takes effect (part 4, 2026-12-22)

- The words cert becomes the owner's recovery cert, and goes to every contact, as soon as K friends are enrolled, even while enrolment is still open (ant's rule: no recovery before three friends). Later friends don't change it.
- A new setup's cert replaces the old one once its K friends are enrolled. Contacts apply a newer cert after their 48 hours (the cert-update rule), and the old cert keeps working until then.
- Test: a recovery with exactly three enrolled and enrolment open (`a_recovery_works_with_exactly_three_enrolled_and_enrolment_open`). Not yet tested: a replacement setup's old cert still working during its 48 hours (contact side).

## Replacing a setup, and the move hint (part 5, 2026-12-22)

- **Replacing a setup.** A new setup can start while friends are enrolled under the old one (ant, 2026-12-22: changing friends is a new setup). The old setup is kept in `words.previous` until the new one has K friends, and its cert stays the owner's recovery cert until then. Contacts apply the new cert after their 48 hours, and the old cert works until then (test `a_replaced_setup_keeps_the_old_cert_for_contacts_for_48_hours`). `words_cancel_setup` puts the old setup back when the new one never reached K (test `a_cancelled_replacement_puts_the_earlier_setup_back`).
- **Not done:** friends still delete their old share when the new share is stored, not 48 hours after the new cert takes effect. A friend can't see when the cert takes effect, so this needs a signal or a timer; decision needed.
- **Move hint (item 4).** `Packet::MoveHint { old }` (protocol 3). A phone that has counted a words move from `old` (in its lookup) sends the hint to the contacts that share an active chat with `old`, and to `old` if it is a contact. The receiver, a contact, marks `old` as hinted, so its next lookup of `old`'s slots happens at once, even if it was just looked at or the contact is silent. The old phone's own hint triggers its own lookup. A hint from a non-contact is refused. The hint carries only the key, so it tells nothing about other contacts. Tests: `a_move_hint_makes_the_next_lookup_of_the_lost_key_happen_at_once`, `a_move_hint_from_a_stranger_is_refused`.
- **Not done:** an end-to-end sim scenario where a counting move makes chat-mates hint each other through the driver (the test drives the handler directly).

## The move hint, end to end, and cancels from first sight (part 6, 2026-12-22)

- **Hint at first sight.** A phone hints the chat-mates of the lost key (and the lost key if it is a contact) when it first sees a words move from it, not when the move counts. The first sight starts the 48 hours, so the hint is what lets the old phone warn and cancel inside the wait. `Node::on_move_first_seen` decides it.
- **Cancels measured from first sight.** A cancel is compared with the words move's effective time as `words_effective_at` gives it (first sight for words moves), on the old phone's side and on contacts' side. Before, a cancel made after the move's signing date plus 48 hours was refused as "already took effect", so an old phone that warned late could not cancel.
- **Test:** `a_hint_gets_the_old_phone_to_warn_and_cancel_in_time` (sim): the contact with the schedule due hints the owner and its chat-mate; the owner warns at once (control: not before the hint); the chat-mate records its first sight; the owner cancels; a contact that saw the move without the cancel follows it at 49 hours (control), and with the cancel it refuses it.
- **Not done (decision needed):** the friends' old shares, and recovery during the overlap of a replacement setup. The hold step (`WordsHoldAnswer`) gives one copy per friend, so a new phone can't choose between two setups, and friends that moved to the new setup disagree with friends that haven't. Keeping the old copy and key until the new cert takes effect needs the ask or the hold answer to name the setup, and the RSA key answer to pick the matching key. Proposed: name the setup by its salt in the hold answer, and let the ask carry the salt; that is a packet change within protocol 3.

## Protocol 3 end step: the 24-word path is removed (part 7, 2026-12-22)

Decided by ant in the design thread (2026-12-22): the 24-word `RecoveryKey` recovery is removed, and the words path is the only recovery. This records the list and its limits.

**Limits.** Version 1 and 2 logs replay exactly as before. The `Authority::RecoveryKey` variant number stays reserved. A version 3 record (rotation or revocation) that uses `RecoveryKey` is refused. The golden v1 and v2 logs from main (made by "Enforce recovery wait in chats") are the replay check.

**The list.**
1. `firl-protocol`: `KeyRotation::verify` and `KeyRevocation::verify` refuse `RecoveryKey` in version 3 (`check_recovery_key_ended`). Done in a local work-in-progress, with its protocol tests (`a_version_3_record_with_the_24_word_path_is_refused`).
2. `firl-rules`: group entries verify rotations, so the refusal applies to them; no rule change is needed. The rules tests' 24-word moves are written as version 2, the shape they were before. Done in the same work-in-progress.
3. `firl-node`: the 24-word moves are no longer written (`on_handover` refuses to make one under version 3). The eight 24-word tests in `tests/recovery.rs` (roadmap 2.5) must be converted to the words path or to refusal. They are not yet converted, so this step is not on this branch yet.
4. `firl-node` (`set_up_recovery`, `begin_recovery`, `recovery_secret`) and `firl-ffi`: the 24-word setup and recovery calls go, or become refusals, once the app no longer calls them. Needs a coordinated change with the Android thread.
5. `firl-prototype` (the old simulator) still builds 24-word moves in `sim.rs`; it's retired or moved to version 2 with the rest.
6. The `RecoveryKey` variant stays in the code, documented as reserved, and the docs (`records.md`, `wire-format.md`) say so.

**Status.** Steps 1 and 2 are written and pass their own tests, but they break the 24-word node tests, so they sit on the local branch `protocol3-end-wip`, not on this branch. Steps 3 to 6 are not started.

## Setup overlap, K222 (step 1 and 2, 2026-12-22, branch words-setup-overlap)

Approved by ant ("Overlap only", 2026-12-22) on the card for this work. Not yet merged; step 3 (the new phone) is not built.

Record changes in protocol 3 (unreleased, so no version bump; recorded here and in `docs/protocol/`):

- `WordsHoldAsk { salt: Option<[u8; 16]> }`: `None` asks for the newest copy; `Some(s)` asks for setup `s`, answered only while that copy is the newest or kept, and its 48 hours have not passed. Anything else is refused.
- `WordsHoldAnswer` gains `older: Option<OlderSetup>` (the previous setup's salt, K, kind, R and cert). Only in the answer to a `None` ask, and only while the friend keeps that copy.
- `WordsAsk` gains `salt: [u8; 16]`. The friend answers an ask with the copy, and the RSA key, for that setup only. A kept copy's ask waits for the person's unlock like any other.

The new phone keeps an older setup only if its cert checks, names the owner and its R, and has no friends list; a forged one is dropped and the newest answer still counts.

Step 2 tests: `the_hold_ask_names_the_setup_and_the_answer_names_the_kept_one`, `the_new_phone_keeps_the_older_setup_the_friend_names`, `a_forged_older_setup_is_not_kept_and_the_newest_answer_still_stands`, `a_kept_setup_is_refused_after_48_hours_and_the_newest_stands`, `an_ask_for_the_kept_setup_waits_for_its_own_unlock_then_is_refused_after_48_hours`.

Step 3, the new phone (built 2026-12-22, after ant chose "keep answers apart"):

- Setups are told apart by their recovery key R, which the owner's signed cert names. At most two R's are tracked (`MAX_SETUPS`): a new R takes a free slot, or pushes out the R whose newest cert is oldest, but only if its cert is newer. Certs are checked to be signed by the owner before they count, so a friend can't push out a real setup with a made-up date.
- A friend whose salt differs under a tracked R is kept apart as its own setup. It is never combined with another setup's pieces, and it doesn't take a slot.
- Each friend contributes at most one newest and one older fact, so at most two setups per friend.
- Pieces, blindings and RSA asks are kept per setup. The asks name the setup's salt, and the friend answers for that setup only.
- The recovery finishes with the newest setup that has K shares. Its shares alone are used.
- The sealed progress holds the setups' facts and their shares, and starts with the tag `WRS1`. No FFI signature changed. A saved recovery from an older version (no tag) is not erased; it fails with "This recovery was started in an older version of firl. Start it again.". A tagged one that doesn't decode fails with "The saved recovery is damaged. You can start it again.". Starting again (`words_recovery_begin`) erases the saved recovery. Neither error erases anything by itself.
- Not tested end to end: an old-format blob sealed by a real older build. The format check is unit-tested on the bytes.
- Guessing: each setup's point is `H(words, salt)` with its own salt, so two setups give no shortcut (test `the_same_words_blind_to_different_points_under_two_setups`).

Tests for step 3: `a_liar_with_a_made_up_salt_does_not_block_the_honest_friends`, `a_lying_friend_is_not_combined_and_the_disagreement_is_reported` (updated to the approved behaviour), and unit tests in `setup_tracking` for the cap, the newest two, stale friends, and made-up salts.
