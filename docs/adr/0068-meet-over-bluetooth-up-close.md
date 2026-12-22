# ADR 0068: Meeting over Bluetooth, up close (Android first)

- **Status:** proposed (asked for by the user on 2026-12-18: "a bluetooth pairing feature if nfc is not available. It must be secure and the phones must be in close proximity. Future proofed for iPhone and Android, developed for Android only")
- **Date:** 2026-12-18
- **Consensus-critical:** no. Bluetooth only carries the touch payload of ADR 0045 (a commitment, an endpoint, a time); the handshake, the emoji, the `MetCert` and every check after it don't change.

## Context
Meeting needs NFC (ADR 0037). Some Android phones have none, some people
keep it off, and two iPhones will never touch (ADR 0038). ADR 0038 point 2
proposed Bluetooth LE plus emoji where touch can't work; on 2026-12-14 the
user moved that to Phase 9 with the rest of the iPhone work. On
2026-12-18 the user asked for it now, on Android, with two conditions: it
must be secure, and the phones must be close together.

What Bluetooth gives and doesn't give:
- It reaches 10 to 30 m, and anyone in range can listen, answer or relay.
  It says nothing about which phone is at the other end. Bluetooth's own
  pairing (numeric comparison) would show a system dialog and still rely on
  people comparing a number, so it adds nothing to the emoji.
- Signal strength (RSSI) says roughly how close a phone is, but a sender
  can lie about it: a strong transmitter or a directional antenna looks
  close from across a room. Proximity by RSSI is a filter against mistakes
  and casual attackers, not a proof.
- ADR 0045's handshake was built for this: every carrier only delivers the
  touch payload, both commitments are fixed before either one-time key is
  shown, so someone in the middle matches the 4 emoji once in 16.7 million.
  Over NFC the emoji are a second check; over Bluetooth they are the check.
- iPhone (Phase 9): CoreBluetooth can scan, advertise and serve GATT while
  the app is open, but an iPhone's advert carries only service UUIDs and a
  local name, no service data, and it can't choose its transmit power.

## Decision
1. **Bluetooth LE is a second carrier for the same touch payload.** In
   `:platform-api` it is `NearbyTouch`, a `PhoneTouch`; on Android
   `BleTouch` in `:platform-android`. The core, the handshake (ADR 0045),
   the emoji and Confirm are the same as for a touch. Nothing in the
   payload is secret or signed (ADR 0045 point 2), so carrying it in the
   open is fine.
2. **When:** only while **Meet someone** is in front and the person chose
   Bluetooth, or the phone has no NFC (then it starts by itself). NFC and
   Bluetooth never listen at the same time. Leaving the screen, or the app
   going to the background, stops advertising, scanning and the GATT server.
3. **Close only.** Each phone advertises at the lowest transmit power and
   puts that power in its advert, and only meets a phone whose signal lost
   at most **50 dB** (changed from 42 dB on 2026-12-18, see point 11) on the way (the median of its readings in the last 3
   seconds, at least 2 of them), which is about 10 cm on the phones measured.
   Both phones check this, about each other: the one that dials checks
   before dialling; the one dialled refuses a phone whose advert it hasn't
   seen that close. If two firl phones are that close, neither meets
   ("More than one phone is close"); if the only one is farther, the screen
   says to hold the phones together. The value was measured on two phones
   (point 11); other makers are checked with T20–T22.
4. **Emoji carry the security, so they can't be skipped.** Over Bluetooth
   the screen says so before the emoji appear ("compare all four") and the
   emoji are shown exactly as after a touch, on both phones, before
   **Confirm** (ADR 0045 point 6). No Bluetooth bonding or system dialog.
5. **The advert** (version 1): service data under the 16-bit id `0xF1A7`
   (a 128-bit id doesn't fit the 31 bytes of an advert): version `1`, a
   **tag** of 4 random bytes (new each time the screen starts listening),
   and the transmit power in dBm as a signed byte, which the phone declares
   at Android's "low" level (-15 dBm). The tag is not an identity: it only
   lets each phone tell which advert belongs to the phone talking to it.
   Phase 9 decides how an iPhone sends the same three values (its local
   name is the likely place, as an iPhone can't send service data); the
   Android scanner reads adverts through one parser (`readAdvert`), so a
   second format is one more function.
6. **Who dials and how the payload moves:** the phone with the smaller tag
   connects to the other's GATT server. It asks for an MTU of 247, then
   works in chunks of 180 bytes over two characteristics of service
   `6a1f3c2e-…-a0c6`: `SEND` (write: 2-byte chunk index, then the chunk of
   its frame, in order) and `GET` (write a 2-byte index, then read the
   answering phone's chunk with that index). A **frame** is version `1`, the
   sender's tag, a 2-byte length and the touch payload (at most 4 KiB, as
   over NFC). The answering phone accepts the dialler's frame only if its
   tag is the one close phone it sees (point 3), and only then asks `mine()`
   for its own payload (null refuses, as over NFC while emoji are
   compared). Each side hands over the other's payload once it has it whole.
7. **Permissions:** Android 12+: `BLUETOOTH_SCAN` (marked
   `neverForLocation`), `BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`, asked
   when Bluetooth meeting starts; Android 9–11: `BLUETOOTH`,
   `BLUETOOTH_ADMIN` and fine location (only up to API 30), which Android
   needs there for any scan. Bluetooth off shows "Bluetooth is off".

8. **Choosing (added 2026-12-18, at the user's request):** on a phone with
   both NFC and Bluetooth LE the Meet screen's status chip ("NFC is on" /
   "Bluetooth is on") is a switch to Bluetooth (`PhoneTouch.canChoose`,
   `choose`), shown in every state so the person can always switch back.
   The choice is kept (`Settings.meetByBluetooth`); the carrier not chosen
   stops first, so the phone still never listens on both.
9. **A dial always ends (added 2026-12-18, found on phones):** a dial
   gives up after 10 s, and goes on without Android's MTU answer after
   1.5 s (an Android 9 phone never gave one on a link that already had it,
   and dialled no more after that); an earlier connection is closed before
   the next one. When phones are heard but none is close, or more than one
   is, the screen says so (point 3), once each time that changes. Leaving
   the screen stops the advert with the callback that started it (a new
   callback stopped nothing, so adverts outlived the screen and piled up),
   and the screen follows Bluetooth being switched off and on.
10. **Every time (added 2026-12-18, at the user's request):** the dialled
   phone hands the dialler's touch to the meeting only after the dialler
   has read its own whole, so a swap that breaks half way leaves both as
   they were; the dialler waits 1 s after a failed dial before the next
   (Android needs the old link gone); the dialled phone accepts 6 dB more
   loss than the dialler (they hear each other a few dB apart; the dialler
   keeps the strict limit). Each step goes to the debug log (ADR 0081) with
   the loudest phone's path loss every 2 s, to tune the limit on phones.
11. **10 cm at most (2026-12-18, the user's decision):** measured on an
   SM-A055F and a BV9800Pro, back to back loses 14–20 dB and 10 cm apart
   45–48 dB; 42 dB refused phones 10 cm apart. The limit is now 50 dB, so
   phones meet up to about 10 cm apart and not beyond.
12. **Bluetooth first, QR codes for developers only (2026-12-18, the
   user's decision):** a phone with NFC too meets over Bluetooth unless the
   person switches the chip to NFC. The QR scanner and its camera library
   are in dev builds only (`:app`'s dev source set); a release build has no
   camera permission, checked by `scripts/check-release-apk.sh`. Release
   builds already never showed codes (ADR 0070). One swap per attempt:
   phones held together otherwise swapped again while the first meeting's
   handshake was on its way, and compared two different meetings (phone run
   2026-12-18). A new attempt is Start touch, or the Meet screen itself after
   a meeting was cancelled, timed out or failed; and the Meet screen gives no
   touch while a meeting is compared or waits for the other's Confirm.
13. **Bluetooth for everyone, NFC for developers only (2026-12-20, the
   user's decision: "lets just use bluetooth, nfc can be available in dev
   mode but bluetooth should work with every device"):** replaces points 2
   and 8 and the NFC part of 12 in release builds, which meet over Bluetooth
   on every phone and have no switch. They hold no NFC code, permission or card
   service: these are in `:platform-android`'s `src/dev`, checked by
   `scripts/check-release-apk.sh`. Dev builds start on Bluetooth and keep
   the chip that switches to NFC. The phone e2e tests meet over Bluetooth;
   meeting by code (dev only) is tested in the core. A phone without
   Bluetooth LE can't meet in a release build. This gives up what NFC added,
   that someone in the middle had to touch both phones: the emoji are now
   always the check (see Security).
14. **After a refusal, wait (2026-12-20, the user's decision):** after **Not
   them**, or when the other phone cancelled, the Meet screen of both phones stops
   listening ("Meeting stopped") until the person taps **Start touch**. Replaces
   point 12's new attempt by itself in those cases: phones still held
   together asked again within 10 s, with new emoji, and hid the message
   (phone run 2026-12-20). Time running out or a failed handshake still
   starts a new attempt by itself.

## Security
- **Someone in the middle over Bluetooth** has to be within range of both,
  answer each phone with their own touch, and show up as close (point 3).
  They then run two handshakes, and the emoji on the two phones differ
  unless they win a 1-in-16.7-million guess (the commitments, ADR 0045). If
  people confirm without comparing, they can win: point 4 and the
  wording are there for that. This is weaker than NFC, where they also
  have to touch both phones.
- **Faking closeness** is possible with a strong or directional
  transmitter, so closeness isn't counted as security (K200). It stops the
  common mistakes: meeting the wrong person's phone across a room or at the
  next table.
- **Tracking:** while Meet is open the phone advertises a fresh random tag,
  no name and no address of its own (Android rotates the Bluetooth address).
  Someone nearby learns that a firl phone is meeting, as over NFC.
- **A stranger writing to the GATT server** gets nothing unless their
  advert was seen close; at most 4 KiB is kept per exchange, chunks must
  come in order, and the payload still has to pass every check in the core.

## Alternatives considered
- **Bluetooth pairing (bonding) with numeric comparison:** a system dialog,
  bonds that outlive the meeting, and no more security than the emoji.
- **Bluetooth as the whole channel (handshake over GATT too):** would work
  without internet, but needs a second transport for the handshake and
  Confirm; the meeting already finishes over iroh (ADR 0045). Offline
  Bluetooth is Phase 5 (5.4); this ADR doesn't block it.
- **No proximity check, emoji only (ADR 0038 as written):** the user asked
  for close proximity; without it, the wrong phone across the room can
  start a meeting and people may confirm by mistake.
- **Ultrasound or a shared motion ("bump"):** not on every phone, or easy
  to fake too; RSSI needs no extra hardware or permission.
- **Advertising the touch payload itself:** an advert holds 31 bytes and
  an iPhone can't send service data (ADR 0038 context).

## Consequences
- Good: phones without NFC (and, later, two iPhones) can meet; nothing in
  the core changes; one handshake for every carrier.
- Bad / costs:
  - A meeting over Bluetooth rests on people comparing the emoji.
  - Three Bluetooth permissions (location on Android 9–11).
  - Chunked GATT is more code than one write, and it can only be checked on
    phones (Android's Bluetooth stack differs by maker: K201).
  - RSSI differs between phones: 50 dB may need tuning per brand (K200).
- Follow-up work: tune the limit on real phones; iPhone advert format and
  CoreBluetooth (Phase 9); a QR fallback in release (ADR 0038 point 3)
  stays undecided.

## Affected modules, flows and docs
- Modules: `:platform-api` (`NearbyTouch`, `PhoneTouch.byBluetooth`,
  `TouchState.NEEDS_PERMISSION`, `TouchProblem.TOO_FAR`, `CROWDED`),
  `:platform-android` (`BleTouch`; `CarrierTouch`, dev only, adds NFC; the pure parts in `BleSwap.kt`), `:feature-meet` (Bluetooth
  wording on the Meet screen), `:app` (Koin, manifest permissions).
- Flows: `docs/architecture/flows/meeting.md`.
- Protocol docs: `docs/protocol/meeting.md` (the Bluetooth carrier).
- Also: ADR 0037, 0038 (point 2 for Android), 0045, ROADMAP 2.3 and Phase 9,
  `docs/known-issues.md` (K200, K201), `docs/manual-testing.md` (T20–T27),
  `docs/threat-model.md`.
