# ADR 0045: Meeting handshake: Noise XX with a key commitment over iroh (Android)

- **Status:** accepted (decided by the user 2026-12-14: "Noise XX with a key commitment first", ADR 0038 point 4; Android first, iPhone in Phase 9)
- **Date:** 2026-12-14
- **Consensus-critical:** no. It is a wire protocol between the two phones that meet, versioned on its own; nothing it carries is stored or ordered except the existing `MetCert`, `DeviceKeys` and `EndpointCert`, whose bytes and checks don't change. Two phones that disagree about it fail to meet; they can't disagree about a group.

## Context
ADR 0037 replaced scanning by touching phones (NFC) and left step 2, the
real handshake, to roadmap 2.3. ADR 0037 planned Noise KK; ADR 0038 proposed
XX with a key commitment first, so one handshake serves every carrier
(touch, Bluetooth LE, a one-way QR). On 2026-12-14 the user accepted only
that point (4) of ADR 0038 and moved the rest (iPhone reads, Bluetooth plus
emoji, one-way QR in release, spike S7) to Phase 9. Carriers now: the NFC
touch on Android, and the dev-only pasted/QR codes of ADR 0033.

Plain XX plus emoji has a known hole: someone in the middle sees one side's
key before choosing their own, so they can try keys until the emoji match
("grinding"). A commitment, sent before the other key is seen, leaves them
one guess per meeting.

## Decision
1. **A new crate, `firl-meet`**, holds the handshake as sans-IO state
   machines (`Initiator`, `Responder`): no network, clock or randomness
   inside; `firl-node` hands in time and 64 random bytes per touch and
   carries the messages. It depends on `firl-types`, `firl-crypto`,
   `firl-protocol` and `snow` (Noise, Apache-2.0 OR MIT), built without OS
   randomness. ADR 0037 placed step 2 in `firl-engine` as consensus-critical;
   the user asked for a non-consensus crate, and nothing here decides group
   state, so `firl-engine` and the consensus crates don't change.
2. **What the touch carries** (`Touch`, postcard, under 150 bytes): format
   version (1), a **commitment** = BLAKE3(`firl/meet/commit/1` ‖ the
   one-time X25519 Noise key), the iroh **endpoint id** and **relay**, and
   the **time**. No identity key, nothing signed, nothing secret.
3. **Who dials:** after a touch both ways, the phone with the smaller
   commitment is the initiator. It dials the other's endpoint over the
   `Transport` port (iroh today; any byte pipe works, ADR 0044).
4. **Messages** (each one exchange: request and answer):
   ```text
   I → R  Hello { I's touch, to: R's commitment }
   R → I  Commit { R's commitment }                (must equal R's touch)
   I → R  Noise XX 1: e                            (e must match I's touch)
   R → I  Noise XX 2: e, ee, s, es, [R's card]     (e must match R's commitment)
   I → R  Noise XX 3: s, se, [I's card]
   R → I  Shown
   ```
   `Noise_XX_25519_ChaChaPoly_SHA256`; the prologue is `firl/meet/1` ‖ a
   hash of both touches (initiator's first), so a changed touch breaks the
   handshake. Noise's ephemeral key **is** the committed one-time key (the
   phone hands `snow` that key instead of letting it draw one). The static
   keys are one-time too: identity is proven by the card, not by `s`.
   The `Commit` message is the one code path for every carrier: a touch
   delivers the commitment early as an extra check; Bluetooth (Phase 9)
   would deliver it only there. A `Hello` must name the responder's
   commitment, so only someone who got the touch can start; one that
   doesn't changes nothing (a stranger can't use the touch up).
5. **The card** (inside Noise, encrypted): the `EndpointCert` (must name
   the endpoint that is talking, as iroh authenticated it), `DeviceKeys`
   (Olm, ADR 0024; same identity key) and an **attestation**. Attestation
   is a hook: dev builds accept none (`Attestation::off`, feature `dev`);
   other builds require one and refuse every card until Phase 3 adds the
   Android Key Attestation check (PLAN.md 3.4, ADR 0003), so a build
   without `dev` can't meet yet.
6. **Emoji:** 4 out of 64 (Matrix's SAS emoji, with names), 24 bits:
   BLAKE3(`firl/meet/emoji/1` ‖ touches hash ‖ initiator's key ‖
   responder's key). Both keys were committed before the other was seen,
   so someone in the middle matches by chance once in 16.7 million. Only
   values fixed by then go in: hashing the final handshake hash instead
   would let them grind the contents of message 3.
7. **Expiry and reuse:** a touch starts a handshake for **60 s** by its
   owner's clock (another phone's touch time may be 30 s off); its keys are
   used once. People have **5 minutes** after the emoji to confirm. While
   emoji are compared, a new touch is refused, and only the phone touched is
   answered.
8. **Confirming** (the encrypted channel left by Noise, explicit nonces,
   each read once): `Confirm { MetCert signature, Olm Hello? }`, answered
   `Waiting`, `Confirm` (the other had confirmed: the meeting is done) or
   `Ack`; `Cancel` for "not them". The `CertBody` is the existing one, with
   its nonces derived from the final handshake hash (BLAKE3(`firl/meet/nonce/1`
   ‖ hash ‖ key)), so both signatures belong to this handshake; `met_at` is
   the later touch time. Nothing is signed before the owner taps
   **Confirm** (ADR 0037); nothing is stored before both did.
9. **Olm during the meeting (fixes K40):** the phone that starts the
   pairwise session (the smaller key, as before) puts its Hello in the first
   meeting message it sends after completing, so both phones have a session
   when the meeting ends. The Hello also waits in its outbox as before (a
   second copy is refused as a replay); when a confirmation carrying it is
   answered, the outbox copy is dropped.
10. **On mismatch:** different emoji mean someone is in the middle (or a
    bug): the person taps **Not them**, the other phone is told, nothing is
    kept. Every failed check (ground key, changed commitment, tampered
    message, wrong card, expired) ends the meeting with a reason and keeps
    nothing; people touch again.
11. **Framing:** meeting messages travel in their own frame, `firl-meet/1`
    then the postcard `Msg`, on the same `Transport` (and the same iroh
    ALPN): its first byte can never start a firl packet frame, so receivers
    tell them apart first. The cert frame of a meeting exchange is the
    magic alone: the caller is nobody's contact yet. Protocol version stays
    1; the meeting format has its own version byte.
12. **Dev paths stay dev:** pasted/QR codes (ADR 0033, 0034) keep working
    in dev builds, beside the touch. They have no emoji and are dev only.

## Security
- **Someone in the middle** must touch both phones with their own device.
  Each phone then talks to their endpoint, so each shows their identity,
  not the other person's, and the emoji differ unless they win a
  1-in-16.7-million guess. Passing the Noise messages through unchanged
  breaks the handshake (the touches differ).
- **Ground key:** a responder or initiator whose Noise key isn't the one it
  committed to is refused (`GroundKey`); a responder whose `Commit` differs
  from its touch is refused (`WrongCommitment`).
- **Overhearing the touch** gives a commitment and an endpoint id: no
  identity key (unlike step 1), nothing to decrypt. The endpoint id is
  long-lived, so a receiver within centimetres learns which phone it was.
- **Replay:** a touch is single-use and expires; a recorded `Hello` names
  an old commitment; channel messages are read once.
- **Forward secrecy** of the meeting: keys are one-time and wiped after.

## Alternatives considered
- **Noise KK (ADR 0037):** needs both keys delivered in advance by a
  trusted channel; fine for a two-way touch, impossible over Bluetooth or a
  one-way QR, so it would need redoing (the user's reason for XX).
- **XX without a commitment:** grindable emoji (ADR 0038).
- **A `Packet` variant in `firl-protocol` for the meeting:** changes a
  consensus-critical crate for something only two phones see.
- **Signing the handshake hash with the identity key before Confirm:**
  stronger proof earlier, but a hardware prompt before the person agreed,
  against ADR 0037 point 2; the endpoint cert bound to the iroh connection
  already shows whose phone it is.
- **Olm one-time keys at the meeting (K20):** would change how
  `firl-engine` starts sessions (consensus-critical, its own ADR). Instead
  the Hello itself travels inside the meeting.
- **6 or 7 emoji:** more to compare; 24 bits with a commitment is above
  Bluetooth's 6-digit pairing (20 bits).

## Consequences
- Good: the real meeting exists in every build (the release build lacks
  only attestation); emoji on both screens; a message right after meeting
  is readable (K40); one handshake for any carrier, including Bluetooth.
- Bad / costs:
  - Three round trips over the network before the emoji show.
  - Release builds can't meet until attestation exists (Phase 3).
  - `snow` is a new dependency.
- Follow-up work: Key Attestation in the card (Phase 3); hardware-key
  signing prompts at Confirm (Phase 3); Bluetooth and iPhone carriers
  (Phase 9, ADR 0038); names and photos in the card (later).

## Affected modules, flows and docs
- Modules: new `firl-meet`; `firl-node` (`meeting`, driver, watcher);
  `firl-ffi` (touch and meeting calls, `MeetingChanged`); `:domain`,
  `:testing`, `:feature-meet`.
- Flows: `docs/architecture/flows/meeting.md`.
- Protocol docs: `docs/protocol/meeting.md`.
- Also: ADR 0037, 0038, PLAN.md §6, ROADMAP.md 2.3, `docs/known-issues.md`
  (K20, K40), `docs/manual-testing.md`, `docs/threat-model.md`.
