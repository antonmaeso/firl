# ADR 0038: Meeting on iPhone: the iPhone reads, Bluetooth and emoji where touch can't

- **Status:** partly accepted (point 4, 2026-12-14); the rest deferred to Phase 9. Point 4 (Noise XX with a key commitment first) is built in ADR 0045; the iPhone parts (the iPhone reads, Bluetooth LE + emoji, one-way QR in release, spike S7) wait for Phase 9 (iPhone)
- **Date:** 2026-12-13
- **Consensus-critical:** yes, through the handshake of ADR 0037 step 2 (roadmap 2.3). Nothing built changes; `MetCert` and the group rules don't change.

## Context
ADR 0037 replaced the QR scan with a touch (NFC) and left open whether
iPhones can take part. Research on 2026-12-13
([write-up](https://claude.ai/artifact/K4XGqzBWSz2Lye2jmmg6kD)) found:

- **An iPhone can read.** Core NFC's `NFCTagReaderSession` sends ISO 7816
  APDUs to a phone that answers as a card, for any app, once the AID
  (`F04649524C01`) is listed in Info.plist. Apple approves nothing extra for
  reading. The app must be in front, Apple shows its own "Ready to scan"
  sheet, and a session lasts at most 60 s.
- **An iPhone can't act as a card**, except through `CardSession` (host card
  emulation, iOS 17.4+, iPhone XS+). Apple grants that entitlement only to
  organisations established in the EEA, for users in the EEA, for listed
  use cases ("device-to-device" is one). Elsewhere, the NFC & SE Platform is
  a paid programme for payments, keys, IDs and tickets. Apple's staff
  confirm there is no other phone-to-phone NFC.
- **The touch is reader-driven both ways** (`TouchSwap.kt`): the reader's
  commands carry its bytes, the card's answers carry the card's. So an
  iPhone that always reads still swaps both payloads with an Android phone.
- **Bluetooth LE works between any two phones while the app is open.** A
  backgrounded iPhone hides its advert from Android (Apple's "overflow
  area"), and Apple advises sending data over a GATT characteristic after
  connecting, not in the advert.
- NameDrop isn't open to apps. Wi-Fi Aware (iOS 26) doesn't reliably pair
  with Android yet. UWB / Nearby Interaction needs another channel first and
  many Android phones lack UWB.

So iPhone to Android can keep the touch everywhere, and iPhone to iPhone
can't, outside the EEA.

## Decision
1. **An iPhone always reads.** It never answers as a card (unless firl one
   day holds the EEA entitlement). The touch protocol stays as it is; an
   Android phone touched by an iPhone falls into the card role by itself.
2. **Bluetooth LE plus emoji where touch can't work**: iPhone to iPhone, and
   phones without NFC. Only while Meet is open, both phones advertise firl's
   service and scan. Each screen shows a short random tag (a colour and a
   word) so people pick the right phone in a crowd; with one phone in range
   it is picked by itself. A GATT characteristic swaps step 2's payload both
   ways. Bluetooth says nothing about which phone is connected, so the
   emoji carry all the security, and both people must compare them.
3. **One-way QR plus emoji stays in release** as the fallback when Bluetooth
   fails, and as the stronger check. One phone shows, the other scans. This
   replaces ADR 0037's "release builds have neither QR nor paste" for QR;
   paste stays dev only.
4. **One handshake for every carrier: Noise XX with a key commitment first,
   replacing KK.** Bluetooth carries no key in advance by a trusted channel,
   and a one-way QR carries only one side's, so KK can't run. Before seeing
   the other's one-time key, the responder sends a hash of its own and
   reveals the key afterwards. The emoji come from the handshake hash. An
   attacker in the middle then gets one guess per meeting, not as many as
   they can compute. NFC and QR only deliver the commitment early: an extra
   check, not another code path.
5. **Spike S7 before 2.3**: an iPhone reads an Android phone running the dev
   build, measuring the swap and its failures as S6 did. It also checks that
   Core NFC passes firl's class `0x80` commands unchanged.

## Security
- **Bluetooth plus emoji** is only as strong as the emoji check. It reaches
  10 to 30 m, so an attacker needn't touch either phone. With the
  commitment, matching 4 emoji by chance is 1 in 4 billion (256 emoji) or
  1 in 17 million (64 emoji). If people skip comparing, someone nearby can sit
  in the middle. The app must make the comparison unavoidable (both screens,
  big, before **Confirm**).
- **One-way QR** adds the camera: an attacker also has to swap the code on
  the screen being scanned.
- **Touch** stays the strongest: a few centimetres, and emoji as well.
- **Without the commitment**, XX plus emoji would let an attacker grind keys
  until the emoji match. Tests must show a ground key is refused.

## Alternatives considered
- **QR only for iPhone to iPhone:** works everywhere, but one more gesture
  than Bluetooth, and the user wants Bluetooth with emoji.
- **Apply for the EEA HCE entitlement now:** needs an organisation in the
  EEA, and covers EEA users only. Can wait until firl has a legal entity.
- **IK or XK (one key carried):** fits NFC and QR, not Bluetooth; two
  patterns means two code paths.
- **Wi-Fi Aware, UWB, NameDrop:** see Context.

## Consequences
- Good: every pair of phones can meet; Android and iPhone keep the touch;
  one handshake to build and test.
- Bad / costs:
  - iPhone users tap a button and see Apple's sheet to touch.
  - Bluetooth meetings rest on people comparing emoji.
  - A camera permission comes back to release builds, for the QR fallback.
  - The handshake gains a commit-reveal message.
- Not known yet: Core NFC with firl's commands on real phones (S7); how
  often an Android phone that is also polling disturbs the iPhone's field.
- Follow-up work: S7; Bluetooth carrier on Android (`:platform-android`)
  and later on iPhone; decide the emoji set size with 2.3.

## Affected modules, flows and docs
- Modules, with 2.3: `firl-engine` (XX plus commitment), `firl-node`,
  `:platform-api` (a carrier port beside `PhoneTouch`), `:platform-android`
  (Bluetooth LE, QR stays), `:feature-meet`. Phase 9: Core NFC reader and
  CoreBluetooth on iPhone.
- Flows: `docs/architecture/flows/meeting.md`.
- Protocol docs: the commitment and handshake, with 2.3.
- Also: ADR 0037, PLAN.md §6, ROADMAP.md (S7, 2.3, Phase 9),
  `docs/threat-model.md`.
