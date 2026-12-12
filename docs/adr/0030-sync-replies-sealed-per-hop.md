# ADR 0030: Sync replies are sealed to the asking member over Olm

- **Status:** accepted (the user chose this option for K23, 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** yes (a new pairwise message body); no change to the group rules or the group log

## Context
Known issue K23: since 1.6 chat is end-to-end encrypted, but the group log's
membership messages (the group's name, who is in it, votes, revocations, key
changes) are readable by anyone holding the frames. Only members are served
sync (ADR 0018), so the exposure is to whatever carries the bytes between
them: iroh relays, Bluetooth, a phone passing data on. Roadmap 1.8 asks for
"encrypted payloads".

## Decision
- **Every sync reply is sealed to the member who asked**, over their pairwise
  Olm session (ADR 0024): a new `DirectBody::Sync { group, payload }` whose
  payload is the encoded `Response` (summary, messages or refusal).
  `firl_engine::sync::seal_reply` / `open_reply`; `open_reply` takes it
  only from the phone asked and only about the group asked.
- The group log itself is unchanged: records stay signed in the clear inside
  the sealed reply, so every member still checks the same bytes and the
  rules don't change. Stored logs are protected at rest by SQLCipher (ADR
  0025).
- Without a pairwise session the responder can't answer; the asking phone
  syncs with other members.
- Sync *requests* (a summary request, or "author, from, to") are not sealed:
  they carry no group content.
- The protocol version stays 1.

## Alternatives considered
- **A group log key**: each record body encrypted with a per-group key
  rotated on membership change. Hides content even from a future relay-only
  "home node", but newcomers need every old key to check history, the rules
  must decrypt before they can apply anything, and a missing key blocks the
  state. Much bigger, consensus-heavy; can be revisited with the home node
  (PLAN.md, v2).
- **Rely on transport encryption only** (iroh's TLS, Noise over Bluetooth):
  protects each link, but not against a relay hop or a phone passing data on,
  and not in the simulator.

## Consequences
- Good: nothing about a group's membership crosses the network readable to
  anyone but the member who asked; relays and passers-by see only who talks to
  whom (Olm headers).
- Bad / costs: two members without a pairwise session (e.g. a recovered
  phone and a contact it couldn't reach) can't sync with each other until
  they have one (K30). The reply is decrypted on arrival, so the asking
  member (already entitled to it) reads it as before.
- Follow-up work: a relay-only home node (v2) would need a group log key.

## Affected modules, flows and docs
- Modules: `firl-protocol` (`DirectBody::Sync`), `firl-engine`
  (`Sessions::seal_sync`, `Received::Sync`, `Payload`; `sync::seal_reply`,
  `open_reply`, `ReplyError`), `firl-prototype` (simulator seals every reply;
  `Sim::wire`)
- Flows: `docs/architecture/flows/sync-catch-up.md`
- Protocol docs: `docs/protocol/records.md` (`Direct`)
