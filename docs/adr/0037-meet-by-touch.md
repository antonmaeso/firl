# ADR 0037: People meet by touching phones (NFC), not by scanning

- **Status:** accepted (approved by the user 2026-12-13; changes PLAN.md §6). Step 1 is built; step 2 is built (roadmap 2.3, 2026-12-14) as decided in ADR 0045: Noise XX with a key commitment instead of KK (ADR 0038 point 4), in the non-consensus crate `firl-meet`
- **Changed by:** ADR 0068 point 13 (2026-12-20): phones meet over Bluetooth; NFC is in dev builds only.
- **Date:** 2026-12-13
- **Consensus-critical:** step 1 no; step 2 yes (a new handshake in `firl-engine`). `MetCert` and the group rules don't change in either.

## Context
Meeting is how everything else in firl is earned: a `MetCert` says two people
stood next to each other. PLAN.md §6 plans a QR scan both ways, then a Noise
handshake over Bluetooth. The dev build (ADR 0033) has the QR part, and using
it showed that two scans in two minutes are awkward. The user doesn't want QR.

Bluetooth alone doesn't say *which* phone is connected, and reaches across a
room; it would lean entirely on people comparing emoji.

Spike S6 (`spikes/s6-nfc/README.md`) tried NFC on a BV9800 Pro and a BV8200:
one touch carries data both ways and the phones settle who reads by
themselves. 400 bytes each way took 0.25 s, 4 KB 2 s. Of 20 touches 16
finished; 2 of the 4 that broke did so in the 4 KB part.

## Decision
1. **A touch replaces the QR scan, and the internet replaces Bluetooth in the
   meeting.** Both open **Meet someone** and touch phones. A broken touch is
   simply repeated.
2. **The touch carries little, and nothing is signed by it.** Each phone then
   shows who it met, and signs only after its owner taps **Confirm**. Both
   must confirm; otherwise nothing is stored.
3. **Built in two steps:**
   - **Step 1, dev build, now:** the touch swaps today's meeting codes as
     bytes (about 390 each way). `Confirm` takes the other's code, as
     scanning does now, and the meeting finishes over iroh (ADR 0033). The
     core's checks stay as they are.
   - **Step 2, before any release (roadmap 2.3):** the touch carries only
     what PLAN.md §6 puts in the QR: protocol version, a one-time X25519 key
     and the time, plus where to reach the phone over iroh. The Noise (KK)
     handshake then runs over iroh. Identity keys, attestation, Olm keys,
     names and photos travel inside it, and both screens show the same 4
     emoji before **Confirm**. It gets its own ADR and tests.
4. **Only while Meet is open** does a phone offer or accept anything by NFC.
   One-time keys and codes are used once and expire as now.
5. **Android decides who reads.** The app never switches reader mode on and
   off: that hung the NFC service of a phone in the spike. It registers again
   when NFC comes back.
6. **QR and paste stay in the dev build**, for the phone tests and phones
   without NFC. Release builds have neither. (ADR 0038, proposed, would keep
   a one-way QR in release as a fallback.)

## Security
- **Better than QR:** a code can't be photographed, or held up in a video
  call. The phones have to be within a few centimetres.
- **Given up:** Bluetooth as a second sign of being close. Someone with relay
  equipment at both phones could carry a touch over a distance. Two people
  who *want* to cheat could do that with the old plan as well; nothing in
  software fully prevents it.
- **Someone in the middle** would need a device touching both phones. In
  step 2 the emoji then differ. Step 1 has no such check: dev only.
- **Overhearing:** in step 1 a receiver very close by could read both public
  identity keys. No secret is sent. Step 2 sends only one-time keys.
- **A stranger's touch** while Meet is open shows a person to confirm, and
  does nothing without the tap. While one person is being asked about or
  waited for, a touch by anyone else is ignored, so the name can't change
  just before the tap. Each screen also shows its owner's own name, to
  compare.

## Alternatives considered
- **QR both ways + Bluetooth (PLAN.md §6):** works on every phone with a
  camera, but slow, and the user rejected it.
- **Bluetooth + emoji only:** every phone has it, iPhones too, but nothing
  shows which phone is connected except people checking carefully.
- **Touch, then Bluetooth:** meets without internet and keeps the second sign
  of closeness, for a second radio that differs between makers. Can be added
  under step 2's handshake later: it only needs a byte pipe.
- **Everything in the touch, attestation included:** seconds of holding
  still, and half of the spike's failures.

## Consequences
- Good: one gesture instead of two scans; no camera permission in releases;
  no race between changing codes.
- Bad / costs:
  - Both phones need internet to finish a meeting.
  - **Phones without NFC can't meet in a release**, until another way is
    decided.
  - **iPhone to iPhone can't touch** outside the EEA: an iPhone can read
    but not act as a card. ADR 0038 (proposed) has the iPhone always read,
    and Bluetooth LE plus emoji, or a one-way QR, where touch can't work.
  - The touch can't be automated; the phone tests keep using paste.
- Not known yet: two phones of the same model, other makers, thick cases.
- Follow-up work: try two phones of the same model before step 2; a fallback
  for phones without NFC; the same touch for linking parent and child and for
  social recovery (PLAN.md §6).

## Affected modules, flows and docs
- Modules, step 1: `:platform-api` (a port for touching), `:platform-android`
  (NFC), `:feature-meet` (touch and confirm), `:domain` and `firl-ffi` (who a
  code belongs to, before taking it), `:app`.
- Modules, step 2: `firl-engine` (handshake), `firl-node`.
- Flows: `docs/architecture/flows/meeting.md`.
- Protocol docs: the touch's payload and the handshake, with step 2.
- Also: PLAN.md §6, ROADMAP.md, `docs/threat-model.md`,
  `docs/manual-testing.md` (T cases).
