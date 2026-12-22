# Flow: meeting in person

**Status:** implemented (roadmap 2.3, ADR 0045): touch, handshake over the network, emoji, confirm; the key attestation check since roadmap 3.1 (ADR 0060). Names and photos later.
**Modules:** `:feature-meet`, `:platform-android` (Bluetooth touch, Keystore signer), `:domain`, `firl-ffi`, `firl-node` (meeting, driver), `firl-meet` (handshake, emoji), `firl-attest` (attestation check), `firl-net-iroh` (Transport), `firl-engine` (Olm sessions), `firl-protocol` (MetCert), `firl-ports` (Store, Transport).

```mermaid
sequenceDiagram
    participant UA as Alice app (:feature-meet)
    participant CA as Alice core (firl-node + firl-meet)
    participant CB as Bob core
    participant UB as Bob app
    Note over UA,UB: both open Meet someone and hold the phones together (Bluetooth)
    UA->>CA: touchOffer()
    UB->>CB: touchOffer()
    Note over UA,UB: the touch swaps the two touches (commitment, endpoint, time)
    UA->>CA: touched(Bob's touch)
    UB->>CB: touched(Alice's touch)
    Note over CA,CB: the smaller commitment dials (here Alice)
    CA->>CB: Hello (Alice's touch, Bob's commitment)
    CB-->>CA: Commit (Bob's commitment)
    CA->>CB: Noise XX 1: e (checked against Alice's commitment)
    CB-->>CA: Noise XX 2: e, ee, s, es, Bob's card (e checked against Bob's commitment)
    Note over CA: Bob's card: records, endpoint, attestation chain (firl-attest, release builds), name and photo (ADR 0065)
    CA->>CB: Noise XX 3: s, se, Alice's card
    CB-->>CA: Shown
    CA-->>UA: Meeting(Bob, 4 emoji)
    CB-->>UB: MeetingChanged, Meeting(Alice, 4 emoji)
    UB->>CB: confirmMeeting()
    CB->>CA: Confirm(Bob's MetCert signature)
    CA-->>CB: Waiting
    UA->>CA: confirmMeeting()
    CA->>CB: Confirm(Alice's signature, Olm Hello)
    CB-->>CA: Confirm(Bob's signature)
    CA-->>UA: ContactAdded(Bob)
    CB-->>UB: ContactAdded(Alice), MeetingChanged
```

## Steps
1. While **Meet someone** is open, `:platform-android` (`BleTouch`:
   Bluetooth held close, ADR 0068; in dev builds `CarrierTouch`, which can be
   switched to NFC, `NfcTouch`; all are the port `PhoneTouch`) asks `:feature-meet` for this phone's touch at each touch
   (`Messenger.touchOffer` → `Node::touch_offer`: fresh one-time keys; refused
   while emoji are being compared) and hands over the other's.
2. `Messenger.touched` → `Driver::touched` → `Node::touched`: the phone with
   the smaller commitment dials the other's endpoint over the `Transport`
   (iroh) and runs `firl_meet::Initiator`; the other answers in its
   `Inbound` (`Node::answer_meeting`, `firl_meet::Responder`). Each checks
   the other's one-time key against its commitment (no ground keys), the
   touches (in the prologue), freshness (60 s), single use, and the other's
   card (endpoint cert naming the endpoint talking, device keys, the
   key attestation: in release builds `firl_attest::verify` with Google's
   roots and this phone's own app id, ADR 0060; none needed in dev builds;
   and the name and photo within their limits, ADR 0065).
3. Both screens show the other person (the name and photo they sent, ADR
   0065, unless named on this phone) and the same **4 emoji**
   (`Meeting`; the responder's app hears `MeetingChanged`). Nothing is signed
   or stored yet.
4. Each person compares and taps **Confirm** (`confirmMeeting`): the phone
   signs the MetCert body (`DeviceSigner`: the Keystore key through
   `firl-ffi`'s `HardwareKey`; nonces from the handshake hash; if the unlock
   window ran out the confirm fails with "unlock the phone, then confirm
   again", the app shows the unlock prompt, and Confirm works again)
   and sends it over the meeting's encrypted channel. The first gets
   `Waiting`; whoever confirms second completes it on both phones: each
   verifies the MetCert, stores the contact (`Store`), and the phone with the
   smaller key puts its Olm Hello (`firl-engine`) into the meeting message,
   so both have a pairwise session at once (K40).
5. Events `ContactAdded` (`MetAgain` if they already were contacts) and
   `MeetingChanged`. Within 5 minutes, or not at all.

## Failure cases
Expired or reused touch · a key that isn't the committed one (ground key) ·
tampered handshake · wrong card (another endpoint, mixed identities, bad
signature; in release no attestation or one that fails: software key,
unlocked bootloader, another app, unknown root) · different emoji → **Not them**
(`cancelMeeting`, the other phone is told, tried 3 times; then both wait for **Start touch**, ADR 0068 point 14) · nobody confirms within 5
minutes · signing cancelled or the key locked (Confirm again after unlocking). Each ends the meeting with a reason
(`MeetingFailed`) and stores nothing; people touch again.

## Dev builds: meeting by code (ADR 0033)
Dev builds keep the older way to meet without NFC, for the emulator and the
phone tests. It has no handshake and no emoji, so it never ships in release
builds.
```mermaid
sequenceDiagram
    participant A as Alice: feature-meet
    participant CA as Alice: core
    participant CB as Bob: core
    participant B as Bob: feature-meet
    A->>CA: meetCode()
    CA-->>A: meeting code (shown as QR / text)
    B->>B: scans or pastes Alice's code
    B->>CB: meet(Alice's code)
    CB->>CA: MetCert half, over iroh
    CA-->>CB: the other half
    Note over A,B: both phones now list each other
```
1. `:feature-meet` shows the phone's own code as a QR and as text.
2. The other phone scans or pastes it, and `Messenger.meet` takes the code;
   whoever takes the second code completes the meeting on both phones.
3. The NFC touch no longer swaps codes: it starts the handshake above.

The core holds **one** meeting by code at a time, so a new code cancels a
half-finished one. `:feature-meet` therefore keeps its code once it took the
other's, until it expires. If the *other* phone replaced its code in between,
taking the new one completes the meeting
(`a_code_replaced_between_the_scans_only_needs_another_scan`).
