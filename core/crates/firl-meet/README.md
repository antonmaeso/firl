# firl-meet

> The meeting handshake: a touch, then Noise XX with a key commitment first, and emoji both people compare (ADR 0045).

**Consensus-critical:** no (only the two phones that meet run it, and it has its own format version; it produces the existing `MetCert` body, whose bytes and checks don't change)

## Purpose
Roadmap 2.3 (ADR 0037 step 2, ADR 0038 point 4): two phones touch, then
prove over the network that they talk to each other and not to someone in
the middle. This crate is that handshake as sans-IO state machines, so it
runs over any carrier the `Transport` port offers (iroh today, a Bluetooth
byte pipe later).

## Responsibilities
- `Offer` / `Touch`: one-time Noise keys and what the touch carries (a
  commitment to the one-time key, endpoint, relay, time).
- `role`: who dials after a touch both ways (the smaller commitment).
- `Initiator` / `Responder`: `Hello` → `Commit` → Noise XX 1, 2, 3 →
  `Shown`, checking each one-time key against its commitment, the touches
  (in the prologue), freshness, single use and the other's `Card`.
- `Met`: the other's checked card, the emoji, the `CertBody` to sign (nonces
  from the handshake hash) and the `Channel` to confirm over (`Inner`:
  `Confirm`, `Waiting`, `Cancel`, `Ack`).
- `emoji`: 4 of 64 emoji (with names) from both touches and both keys.
- The meeting frame (`MAGIC` ‖ postcard `Msg`) and its limits.

**Not responsible for:**
- Signing, storing contacts, Olm sessions, deciding when people confirm
  (`firl-node`); carrying bytes (`firl-net-iroh`, `firl-ports`); the NFC
  touch itself (`:platform-android`); checking a real key attestation
  (`firl-attest`, handed in by `firl-node` through `Attestation::with`,
  ADR 0060; here only the hook).

## Public API
- `Offer::new(endpoint, relay, now, random: [u8; 64])`, `Offer::touch`;
  `Touch` (`to_bytes`, `from_bytes`), `MAX_TOUCH`; `role(mine, theirs)`, `Role`.
- `Initiator::start(offer, their_touch, now)` → `Hello`; `on_commit` →
  Noise 1; `on_noise2(msg, my_card, attestation)` → Noise 3 and `Met`.
- `Responder::new(offer, expected_touch)`; `on_hello(msg, caller_endpoint, now)`
  → `Commit`; `on_noise1(msg, my_card, now)` → Noise 2;
  `on_noise3(msg, attestation)` → `Shown` and `Met`; `taken`, `caller`,
  `into_offer`, `touch`.
- `Met` (`their_key`, `card`, `their_touch`, `emoji`, `channel`,
  `initiator`, `met_at`, `cert_body(me)`); `Channel::seal` / `open`; `Inner`.
- `Card` (`cert`, `device_keys`, `attestation`, `profile`; `check`), `Profile` (`name`, `photo`; `is_valid`), `is_jpeg`, `MAX_PROFILE_NAME` (160 bytes), `MAX_PHOTO` (32 KiB, a JPEG; ADR 0065), `Attestation`
  (`required()` refuses every card; `with(check)` runs a handed-in check on
  the card's identity key and attestation bytes, ADR 0060; `off()` with
  feature `dev` only).
- `Msg`, `to_frame`, `from_frame`, `is_meet_frame`, `MAGIC`, `CALLING`, `MAX_MEET_FRAME`.
- `emoji::TABLE`, `emoji::COUNT`, `emoji::show`.
- `MEET_VERSION`, `TOUCH_LIFETIME_SECS` (60), `CONFIRM_LIFETIME_SECS` (300),
  `CLOCK_SKEW_SECS` (30), `MeetError` (`reason`).

## Commands / events
None: `firl-node` turns these steps into commands (`touch_offer`, `touched`,
`confirm_meeting`, `cancel_meeting`) and the `MeetingChanged` event.

## Ports
- **Uses:** none (sans-IO: time and randomness are arguments).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto` (BLAKE3 for commitments, emoji, nonces), `firl-protocol` (records, canonical postcard); external: `snow` 0.10 (Noise; Apache-2.0 OR MIT; default features off: X25519, ChaCha20-Poly1305, SHA-256, no OS randomness; pulls in `blake2` 0.11, MIT OR Apache-2.0), `serde`, `zeroize`.
- **Used by:** `firl-node` (meeting by touch); `core/fuzz`.

## Invariants & security guarantees
- Both phones see the same emoji and each other's identity (`two_phones_see_the_same_emoji_and_each_other`); every meeting has its own emoji and MetCert nonces (`every_meeting_has_its_own_emoji_and_nonces`).
- 🔒 Someone in the middle with their own keys gets different emoji on the two phones and shows their own identity (`someone_in_the_middle_shows_different_emoji`); passing Noise through with changed touches breaks the handshake (`passing_noise_through_with_swapped_touches_breaks`).
- 🔒 A ground key is refused: a responder whose Noise key isn't its commitment (`a_responder_that_changes_its_key_after_committing_is_refused`), a changed `Commit` (`a_changed_commitment_is_refused`), an initiator whose key isn't its touch's (`an_initiator_that_changes_its_key_is_refused`).
- 🔒 Touches expire (60 s own, with 30 s skew for the other's) at every step (`an_expired_touch_is_refused`) and are used once; a recorded `Hello` doesn't work on a new touch, and one without the touch's commitment doesn't use it up (`a_replayed_touch_is_refused`); once the touch delivered the other's touch, only that phone is answered, from its own endpoint (`only_the_phone_touched_is_answered`).
- 🔒 A card for another endpoint, with mixed identities, a bad signature or (where required) no attestation is refused, and a handed-in check sees the card's own key and attestation bytes (`a_wrong_identity_is_refused`).
- 🔒 Any changed byte in a Noise or channel message ends it (`a_tampered_transcript_is_refused`); channel messages are read once.
- Messages out of turn change nothing (`messages_out_of_turn_or_for_another_meeting_are_refused`).
- 🔒 One-time secrets are wiped on drop; `Debug` of touches, offers, messages, cards and `Met` shows no key, commitment or emoji (`debug_shows_no_keys`, `debug_shows_no_contents`, `errors_say_something`).
- No OS randomness and no clock inside: the caller's 64 bytes are the only randomness.

## Errors
`MeetError`: `Malformed`, `Version`, `Expired`, `Own`, `NotThisMeeting`, `OutOfTurn`, `GroundKey`, `WrongCommitment`, `Broken`, `BadCard`, `WrongEndpoint`, `Attestation`. Each ends the meeting (except a stranger's `Hello` and messages out of turn, which change nothing); the people touch again. `reason()` is a short text for the person, holding no key or emoji.

## Testing
- Unit tests in `src/` (`handshake_tests.rs`, `touch.rs`, `wire.rs`, `emoji.rs`): the happy path and every attack above.
- Integration: `firl-node` `tests/node.rs` (meeting by touch over an in-memory transport, K40), `tests/iroh.rs` (over real iroh on localhost), `tests/pipe.rs` (over a 20-byte-MTU byte pipe); `firl-ffi` `tests/two_phones.rs` and `kotlin-tests`.
- Fuzzing: `core/fuzz` target `meeting` (touches, frames, `Node::answer_meeting`, `Node::touched`).
- Run: `cd core && cargo test -p firl-meet`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`.
- Protocol: `docs/protocol/meeting.md`.
- ADRs: 0037, 0038 (point 4), 0045; 0024 (Olm keys in the card), 0003 (attestation), 0060 (the attestation check).
