# ADR 0065: Names and photos are swapped at the meeting

- **Status:** proposed
- **Date:** 2026-12-17
- **Consensus-critical:** no

## Context
After a meeting by touch, each phone called the other person `contact-…`
(the start of their key) with no photo, until the owner renamed them by
hand (K143). PLAN.md §6 point 5, ADR 0037 and ADR 0045 already planned
for names and photos to travel inside the meeting handshake and show next
to the emoji; ADR 0062 kept the welcome's name on the phone ("never sent")
until then. ant asked for it on 2026-12-16 ("Names and photos swapped at
the meeting").

## Decision
1. **In the card.** `firl_meet::Card` gets a `Profile { name, photo }`.
   It travels inside Noise messages 2 and 3, encrypted, with the endpoint
   cert, device keys and attestation. Nothing else carries it: no relay,
   group or server ever sees a name or photo.
2. **Limits, checked by the receiver** (`Card::check`, else `BadCard`):
   a name of at most 160 bytes; no photo, or a JPEG (starts `FF D8 FF`,
   ends `FF D9`) of at most 32 KiB. Only JPEG, so a phone decodes one
   format from strangers. `MAX_MEET_FRAME` grows to 66 KiB: the largest
   card (16 KiB attestation, 32 KiB photo) fits in one Noise message.
3. **Not signed**: the name and photo are what the other phone says, like
   the person standing there. The Noise channel binds them to the phone
   that touched (its endpoint cert, ADR 0045).
4. **On the confirm screen** the other's name and photo show above the
   emoji ("Is this Ana?"). Their key's name stays on the screen to compare.
5. **On the contact**: a new contact gets the name they sent (cleaned like
   a typed one: one line, no invisible characters, 40 characters). **A name
   chosen on this phone always wins**: meeting again only fills a name that
   is still `contact-…`. The photo is the one from the **last** meeting (a
   new one replaces it; none removes it), kept in a `photos` table.
6. **Sending**: the app keeps the owner's name and photo
   (`Settings.ownName`, `Settings.ownPhoto`) and gives them to the core when
   the phone opens and when they change (`FirlNode.set_profile`, in memory
   only). The app makes the photo itself: a 256 × 256 JPEG cut from the
   middle of the picked one, re-encoded, so its metadata (place, time,
   camera) is left behind.
7. The meeting format version stays 1: nothing has shipped (as for the
   protocol version).

## Alternatives considered
- **After Confirm, in the sealed channel:** nobody in the middle would see
  them, but then the confirm screen can't show who it is, which is the
  point of PLAN.md §6 point 5.
- **Signed by the identity key:** a hardware prompt before the person
  agreed (against ADR 0037 point 2), and nothing gained: names aren't
  claims anyone checks.
- **Updating names and photos later over the pairwise session:** useful,
  but a new `Direct` kind; left for later (K147).
- **Any image format:** more decoders exposed to strangers' bytes.

## Consequences
- Good: people see each other's name and face straight away; nothing to
  rename; the photo picker needs no permission.
- Bad / costs:
  - 🔒 Before Confirm, someone in the middle of a touch (who would then show
    different emoji) gets the name and photo (K148). Same for a stranger's
    touch while Meet is open.
  - A changed name or photo reaches a friend only at the next meeting (K147).
  - A card can be 48 KiB larger: still one Noise message.
- Follow-up work: K147 (send changes over the pairwise session).

## Affected modules, flows and docs
- Modules: `firl-meet` (card), `firl-node` (`meeting`, `names`, `persist`,
  `recovery`), `firl-ffi` (`set_profile`, `photo`, `Meeting.photo`);
  `:domain`, `:testing`, `:platform-api` (`PhotoPicker`, `Settings.ownPhoto`),
  `:platform-android` (`AndroidPhotoPicker`, `Photos`), `:designsystem`
  (`Avatar` photos), `:feature-onboarding`, `:feature-settings`,
  `:feature-meet`, `:feature-contacts`, `:feature-chat`, `:feature-groups`,
  `:app`.
- Flows: `docs/architecture/flows/meeting.md`.
- Protocol docs: `docs/protocol/meeting.md`.
- Also: ADR 0062 (the name is now sent), `docs/known-issues.md` (K143 closed,
  K147, K148), `docs/manual-testing.md`.
