# Flow: meeting in person

**Status:** design. Implemented in Phase 2 (`firl-engine` handshake) and Phase 3 (Android).
**Modules:** `:feature-meet`, `:platform-android` (QR, BLE, DeviceSigner), `firl-ffi`, `firl-node`, `firl-engine` (handshake, sessions), `firl-protocol` (MetCert), `firl-rules`, `firl-ports` (Store).

```mermaid
sequenceDiagram
    participant UA as Alice app (:feature-meet)
    participant CA as Alice core (firl-node/firl-engine)
    participant CB as Bob core
    participant UB as Bob app
    UA->>CA: StartMeeting
    CA-->>UA: QrPayload (one-time key, BLE id, time)
    UB->>CB: StartMeeting
    CB-->>UB: QrPayload
    UA->>CA: ScannedQr(Bob's payload)
    UB->>CB: ScannedQr(Alice's payload)
    CA->>CB: Noise handshake over Bluetooth (Transport)
    CA->>CB: identity key, attestation, Olm keys (encrypted)
    CB->>CA: identity key, attestation, Olm keys (encrypted)
    CA-->>UA: ConfirmPerson(name, photo, emoji code)
    CB-->>UB: ConfirmPerson(name, photo, emoji code)
    UA->>CA: Confirm
    UB->>CB: Confirm
    CA->>CB: signature over MetCert body (DeviceSigner)
    CB->>CA: signature over MetCert body (DeviceSigner)
    CA-->>UA: ContactAdded(Bob)
    CB-->>UB: ContactAdded(Alice)
```

## Steps
1. Each app sends `StartMeeting`; the core returns a `QrPayload` (expires after 30 s, single use).
2. Each scans the other's code (`ScannedQr`). The core rejects expired or reused payloads.
3. The cores open a Bluetooth `Transport` and run a Noise KK handshake using the one-time keys from the QR codes. A relay attacker can't complete it. (ADR 0037 moved this over iroh; ADR 0038, proposed, would make it Noise XX with a key commitment first, the same for a touch, Bluetooth LE or a one-way QR, with the iPhone always the one that reads a touch.)
4. Inside the encrypted channel they exchange identity public keys, **attestation** (verified; required in release builds, ADR 0003) and Olm keys: signed `DeviceKeys` (Curve25519 identity key + fallback key, signed by the identity key; ADR 0024).
5. Both apps show the other person's name, photo and the same **emoji code**; both users confirm.
6. Each core asks `DeviceSigner` to sign the MetCert body; signatures are exchanged; each stores the MetCert. The cores start a pairwise Olm session (`firl-engine` `Sessions::start`: a `Hello` pre-key message, confirmed by a `Hello` back) and store it (`Store`). (Implemented in `firl-engine` and simulated in `firl-prototype` since 1.6.)
7. Event `ContactAdded` (`MetAgain` if they already were contacts). If either party is supervised, the contact is pending until a parent approval arrives (`guardian-approve-revoke.md`).

## Today (dev build, ADR 0033 and 0037 step 1)
```mermaid
sequenceDiagram
    participant A as Alice: feature-meet
    participant NA as Alice: NfcTouch
    participant NB as Bob: NfcTouch
    participant B as Bob: feature-meet
    Note over NA,NB: the phones touch, and whoever sees the other first reads
    NA->>A: mine()
    A-->>NA: fresh meeting code
    NB->>B: mine()
    B-->>NB: fresh meeting code
    NA->>NB: START, SWAP pieces, END with hashes
    NB-->>NA: its own pieces and hash
    NA->>A: onTheirs(Bob's code)
    NB->>B: onTheirs(Alice's code)
    A->>A: whoseCode: Is this Bob?
    B->>B: whoseCode: Is this Alice?
    Note over A,B: each taps Confirm: meet(code), finished over iroh
```
1. `:feature-meet` shows the Meet screen; only then does `NfcTouch`
   (`:platform-android`, port `PhoneTouch`) offer or accept anything.
   **Start touch** makes it listen again from scratch, as if the screen had
   just opened.
2. One touch swaps both codes (`TouchSwap.kt`). Either both hashes match, or
   the touch counts as broken and is repeated.
3. `Messenger.whoseCode` asks the core who the code belongs to. The core
   checks it, but signs, sends and keeps nothing (`Node::whose_code`).
4. The person confirms, and `Messenger.meet` takes the code. Whoever confirms
   second completes it on both phones. "Not them" makes a new code, so the
   one given away is useless.

Without NFC, each phone takes the other's QR or pasted code instead, with no
question asked; there is no Bluetooth. The core holds **one** meeting at a time, so a new code
cancels a half-finished one. `:feature-meet` therefore keeps its code once it
took the other's, until it expires. If the *other* phone replaced its code in
between, taking the new one completes the meeting
(`a_code_replaced_between_the_scans_only_needs_another_scan`).

## Failure cases
Expired/reused QR · handshake failure (possible attack) · attestation invalid · user rejects emoji/person · signing cancelled. Each produces `MeetingFailed(reason)` and stores nothing.
