# ADR 0047: Recovery discovery: "I moved" cards in the Mainline DHT

- **Status:** proposed (waiting for the user's approval).
- **Date:** 2026-12-14
- **Consensus-critical:** no (no record, rule, frame kind or protocol
  version changes; the card is a container of existing signed records that
  only `firl-node` reads, like the dev meeting code)

## Context
Roadmap 2.5: a phone restored from the 24 words starts knowing nothing but
its recovery key `R`, so its contacts must find it (PLAN.md §3.5: "publishes
a small signed 'Alice moved, here's how to reach her' record in iroh's public
address directory, keyed by your recovery public key"; ADR 0008, ADR 0023,
K17). Until now this was simulated (`firl-prototype` looks among reachable
phones), and `firl-node` had no recovery at all (K71). Also open: a
recovered phone and a contact have no pairwise Olm session (K30), and every
sealed sync reply needs one (ADR 0030).

Constraints:
- **No company in the middle** (goal 7): no lookup service run by a company,
  and firl's own servers store nothing (ADR 0007).
- **No consensus changes**: no new signed record, no packet change, protocol
  version stays 1 (the task's limit; ADR 0023 never defined `MovedNotice`'s
  bytes, and a new record would need the user's approval).
- Privacy: whatever is published must not show who knows whom.

What iroh offers doesn't fit as is: its address lookup publishes an
*endpoint's* addresses keyed by the endpoint's own Ed25519 key, through
pkarr relays (n0's by default) or the Mainline DHT. Our lookup key is a
P-256 recovery key, and the new phone's endpoint key is exactly what the
contacts don't know yet.

## Decision
1. **Where: the Mainline DHT** (BitTorrent's distributed hash table, BEP 44
   mutable items), through a new `Directory` port (`firl-ports`):
   `publish(slot, value)` and `lookup(slot) -> values`, values ≤ 990 bytes,
   opaque and unchecked. Adapters: `MemoryDirectory` (tests) and
   `MainlineDirectory` (`firl-net-iroh`, the `mainline` crate). Millions of
   independent nodes; the bootstrap nodes are only used to join and can be
   replaced (`--dht host:port`, e.g. a node on the user's own relay
   machine). A BEP 44 item is signed by an Ed25519 key whose seed is the
   slot itself, salt `firl/1`.
2. **What: a card** (`firl_node::directory::Card`), postcard-encoded:
   `{ version, endpoint: EndpointCert, keys: DeviceKeys, recovery:
   Option<RecoveryCert> }`. Every record in it is one that already exists
   and is signed on its own. A card is valid only if every record verifies
   and all name the same identity. Nothing about contacts or groups is in
   it.
3. **Two slots, both derived from a public key only contacts know**:
   - *moved slot* of a recovery key `R`: `BLAKE3("firl/directory/moved/v1" ‖ R)`;
     the recovered phone `N` publishes its card there, with its
     `RecoveryCert(N, R)` signed by `N` **and by `R`**: that signature is the
     "I moved" proof.
   - *card slot* of an identity key `C`: `BLAKE3("firl/directory/card/v1" ‖ C)`;
     a contact leaves its own card there just before handing over (step 5),
     so the new phone gets `C`'s encryption keys and endpoint.
   Each card is sealed with ChaCha20-Poly1305 under
   `BLAKE3("firl/directory/{moved,card}-seal/v1" ‖ key)`, a random 12-byte
   nonce, the slot as associated data: the DHT, and anyone crawling it, sees
   only random-looking bytes under random-looking ids.
4. **Recovery keys travel at the meeting**: the (dev) meeting code carries
   the shower's `RecoveryCert`; proofs (`ProofsAsk` answers) carry it too,
   so groups register it (ADR 0023) and a phone that set up recovery later
   still gets it to contacts who create groups with it. *Corrected
   2026-12-20:* a meeting by touch (ADR 0045), the only kind in release
   builds, didn't hand it over, so a friend without a chat made since couldn't
   find the recovered phone. It is now sent right after such a meeting, in
   the `Proofs` packet ADR 0063 already uses, and again until it arrives.
5. **The flow** (`docs/architecture/flows/recovery-qr.md`):
   1. New phone `N`: `begin_recovery(words)` signs `RecoveryCert(N, R)`,
      keeps the secret **in memory only**, publishes its moved card, and
      republishes hourly for 30 days.
   2. Contact `C` of the old key `K` looks up `K`'s moved slot (rarely, see
      6). It accepts a card only if its recovery cert is for another key,
      signed by **the recovery key `C` registered for `K`**, made **no
      earlier than** `K`'s cert (whole seconds), for a key it doesn't know (so
      an old card, or the old phone's own, can't be replayed),
      not older than 30 days and not more than 5 minutes ahead.
   3. `C` publishes its own card, then sends `N` the **hand-over**: an
      existing `Packet::Proofs` with `MetCert(K, C)`, `RecoveryCert(K, R)`
      and `C`'s own recovery cert. While its recovery is open, `N` accepts a
      stream from a stranger, but answers nothing except a hand-over, and
      that only if the MetCert pairs `K` with the caller (whose endpoint
      the connection authenticated) and `K`'s cert names `R`.
   4. `N` signs `KeyRotation(K → N, RecoveryKey(R))` (once per old key;
      later hand-overs get the same move) and answers `Proofs { recovery:
      [RecoveryCert(N, R)], moves: [CarriedMove] }`. It keeps `C` as
      *waiting* (saved) until it finds `C`'s card.
   5. `C` checks the rotation (`K → N`, the card's key, signed by the
      registered `R`), replaces contact `K` by `N` (same name; the MetCert
      with `K` counts for `N` through the move, ADR 0031), posts
      `KeyChange::Rotation` into every group where `K` is still active, pokes
      the members, and starts the Olm session with `N` (**K30**).
   6. `N` looks up `C`'s card slot: `C` becomes a contact, the session
      completes, `C`'s pokes and sync replies get through, and `N` is back
      in every group, reading new messages only (fresh start, ADR 0024).
   7. A recovery restarted mid-way (the secret is never saved) resumes when
      the words are typed again.
6. **When to look**: a contact is looked up only while it can't be reached
   (it is waiting for a retry), at most every 6 hours; the CLI's `find`
   looks for everyone at once. Every lookup tells the DHT nodes near that
   slot that *someone* at this IP wants it, so looking up everyone all the
   time would let those nodes guess who knows whom.
7. Protocol version stays **1**; no record, packet or rule changes.

## Alternatives considered
- **A new signed `MovedNotice` record** (PLAN.md's wording): cleaner, but a
  consensus change needing the user's approval; the moved card proves the
  same with existing records (`RecoveryCert` signed by `R`), and the move
  itself is the existing `KeyRotation`.
- **iroh's pkarr / DNS address lookup (`dns.iroh.link`)**: n0's servers, a
  company service; and keyed by the endpoint key, which contacts don't know.
  Running our own pkarr relay would make firl's server store data (ADR 0007).
- **iroh's Mainline address lookup crate**: publishes endpoint addresses
  under the endpoint key in clear; same keying problem, and it would show
  every phone's endpoint to the world.
- **Contacts asking each other** ("has anyone seen Alice's new phone?"):
  needs new packets (protocol change), and fails when Alice's contacts are
  all away; a good addition later, not a replacement.
- **Publishing every phone's card all the time** (a standing phone book):
  more DHT traffic and exposure for every phone, for a rare event. Only a
  recovered phone, and a contact answering it, publish.
- **Deriving the BEP 44 writer key from the recovery secret** (so only the
  owner could write the moved slot): contacts would need its public key,
  which no existing record carries.

## Consequences
- Good: a phone restored from the words is found by its contacts with no
  company and no firl server; chat resumes in every group; K17 and K30 (for
  recovered phones) are solved, K71 narrowed; forged, replayed and stale
  cards are refused, and strangers learn nothing.
- Bad / costs (in `docs/known-issues.md`):
  - Anyone who knows `R` (contacts, fellow group members) can write the
    moved slot, and a BEP 44 writer with a huge `seq` can keep the genuine
    card out (K110): denial of service only, never a forged move; the
    fix is meeting again.
  - Lookups and publishes show IP addresses to DHT nodes near the slot
    (K111); rate limits reduce, but don't remove, what they can infer.
  - Until a contact looks, the recovered phone waits: up to 6 h after the
    contact first fails to reach the old phone (K112).
  - New dependencies: `mainline` 8 (and `futures-lite`) in `firl-net-iroh`,
    `chacha20poly1305` in `firl-node` (already in the tree through
    vodozemac). `cargo deny` isn't set up in this repository yet.
  - The dev meeting code grows by a recovery cert (about 200 bytes), and
    codes from builds before this change can't be read (dev only).
- Follow-up: the app's recovery screens and FFI (`:feature-recovery`,
  Phase 3); social recovery (Phase 5); contacts asking each other as a
  second path; a DHT node on the user's relay machine as bootstrap.

## Affected modules, flows and docs
- Modules: `firl-ports` (`Directory`, `MemoryDirectory`, contract),
  `firl-net-iroh` (`MainlineDirectory`), `firl-node` (`directory`,
  `recovery`, driver, meeting code, proofs), `firl-cli` (`recovery`,
  `restore`, `find`, `--dht`).
- Flows: `docs/architecture/flows/recovery-qr.md`.
- Protocol docs: `docs/protocol/records.md` (`MovedNotice` row: the card
  instead, not a record).
