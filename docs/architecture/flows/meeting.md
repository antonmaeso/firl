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
3. The cores open a Bluetooth `Transport` and run a Noise KK handshake using the one-time keys from the QR codes. A relay attacker can't complete it.
4. Inside the encrypted channel they exchange identity public keys, **attestation** (verified; required in release builds, ADR 0003) and Olm keys: signed `DeviceKeys` (Curve25519 identity key + fallback key, signed by the identity key; ADR 0024).
5. Both apps show the other person's name, photo and the same **emoji code**; both users confirm.
6. Each core asks `DeviceSigner` to sign the MetCert body; signatures are exchanged; each stores the MetCert. The cores start a pairwise Olm session (`firl-engine` `Sessions::start`: a `Hello` pre-key message, confirmed by a `Hello` back) and store it (`Store`). (Implemented in `firl-engine` and simulated in `firl-prototype` since 1.6.)
7. Event `ContactAdded`. If either party is supervised, the contact is pending until a parent approval arrives (`guardian-approve-revoke.md`).

## Today (dev build, ADR 0033)
Each phone takes the other's QR or pasted code; there is no Bluetooth and no
confirmation yet. The core holds **one** meeting at a time, so a new code
cancels a half-finished one. `:feature-meet` therefore keeps its code once it
took the other's, until it expires. If the *other* phone replaced its code in
between, taking the new one completes the meeting
(`a_code_replaced_between_the_scans_only_needs_another_scan`).

## Failure cases
Expired/reused QR · handshake failure (possible attack) · attestation invalid · user rejects emoji/person · signing cancelled. Each produces `MeetingFailed(reason)` and stores nothing.
