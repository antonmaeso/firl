# ADR 0033: Phones talk over iroh: endpoint certificates and network packets

- **Status:** accepted (the user approved it, 2026-12-12)
- **Date:** 2026-12-12
- **Consensus-critical:** no for the group rules and the group log (nothing they check changes); **yes for the wire** (a new signed record and a new packet layer every phone must read the same way)

## Context
The fast track (ROADMAP §1a, milestone A) needs two real devices to sync
through a relay on the user's Raspberry Pi. PLAN.md already chose iroh (QUIC,
hole punching, self-hosted `iroh-relay`) and an iroh endpoint key
(Ed25519) **certified by the device's identity key** (PLAN.md §3, key table).
What isn't decided yet: the certificate's bytes, how a phone knows which
endpoint belongs to which contact, and how sync requests, sealed replies
(ADR 0030) and Olm messages are framed on a QUIC connection.

## Decision
1. **Endpoint certificate.** A new signed record
   `EndpointCert { version, identity, endpoint: [u8; 32], relay: Option<String>, created_at, sig }`,
   frame kind **15**, signed by the identity key under the label
   `firl/endpoint` over `(identity, endpoint, relay, created_at)`. The iroh
   secret key is random, kept in the store, and re-created (with a new cert)
   if lost. A newer cert from the same identity replaces an older one.
2. **Exchanged at meeting.** The meeting payload carries both phones'
   `EndpointCert`s (in the dev pasted-QR exchange now; in the Noise handshake
   at roadmap 2.3), and a newer cert replaces an older one when a contact
   presents it. A phone connects only to endpoints certified by its
   contacts, and answers a stream only when its first packet is a cert from
   a contact whose `endpoint` equals the QUIC-authenticated remote endpoint
   id. Anyone else gets no answer: strangers can't even ask for a summary.
3. **Packets.** ALPN `firl/1`. Each exchange uses one QUIC bidirectional
   stream: the caller's `Cert`, then one request; the answer comes back on
   the same stream. Sending the cert on every stream (not once per
   connection) keeps both sides stateless across reconnects, for one
   signature check per exchange. Each packet is
   `length (u32 big-endian, at most 1 MiB) ‖ frame`,
   with a new frame kind **16** `Packet`:
   - `Cert(EndpointCert)`: first packet on every stream;
   - `Direct(Direct)`: Olm messages (Hello, key shares, refreshed certs);
   - `Ask { group, request }`: a sync request (`Summary` or `Fetch`), as in
     ADR 0030 not sealed;
   - `Reply { group, sealed: Direct }`: the answer, sealed to the asker
     (ADR 0030), on the same stream;
   - `Poke { group }`: "I have something new in this group"; the receiver
     syncs that group when it can. Carries no content. This is also how a
     new member learns a group exists: it syncs, and only members are
     answered (ADR 0018), so a poke can't put anyone in a group.
   - `ProofsAsk { members }` / `Proofs { certs, guardians, approvals, recovery, moves }`:
     before creating a group or adding someone, the adder asks the people
     concerned for the MetCerts (and links) **between them and the listed
     members only**, which the rules need in `Create` / `Add`. Answered only
     to a contact, never with certs about anyone not listed.
   - `Meet { sig, device_keys, cert }`: the second half of a **dev** meeting
     (pasted codes, no Bluetooth): after both codes were scanned, each phone
     sends its MetCert signature over the network. Accepted only from the
     endpoint certified in a code this phone scanned and only while that
     code is fresh (`QR_LIFETIME_SECS`). Compiled only with the `dev`
     feature; roadmap 2.3 replaces it with the Bluetooth/Noise handshake.
   The packet frame uses the same version header and the same "refuse newer
   before parsing" rule as every other frame (ADR 0020).
4. **Relays and addresses.** The relay is configured (`RelayMode::Custom`;
   the Pi in development). n0's public relays (except in dev builds since ADR 0040) and address lookup are off;
   a contact's address is their certified endpoint id plus the relay in
   their cert. Public address lookup for moved identities stays roadmap 2.5.
5. **Delivery stays sync.** Nothing is pushed except Olm messages and pokes;
   group messages always travel as sync replies, so the first-responder
   planner, `admit` and the rules are unchanged. The protocol version stays 1.

## Alternatives considered
- **Use the identity key as the iroh key:** impossible; the identity key is
  P-256 in secure hardware and iroh needs an Ed25519 key it holds itself.
- **iroh-gossip / iroh-docs for delivery:** would add a second replication
  scheme beside ours; our sync already gives order, checks and first
  responders.
- **A long-lived stream with request ids:** fewer streams, but QUIC streams
  are cheap and one-per-exchange keeps cancellation and errors simple.
- **Learn endpoint ids from the first connection (trust on first use):**
  weaker than certifying them in person at the meeting, which we already do.

## Consequences
- Good: only met contacts can open a firl conversation with a phone; relays
  and the network see QUIC-encrypted bytes, and group content is also sealed
  per hop (ADR 0030).
- Bad / costs: one more record and one more frame kind; a phone that loses
  its endpoint key must hand a new cert to contacts (over Olm, as a
  `Direct`, or by meeting again).
- Follow-up: Bluetooth (2.2) carries the same packets over a byte pipe;
  2.3 moves the cert exchange into the Noise handshake; 2.5 adds lookup.

## Affected modules, flows and docs
- Modules: `firl-protocol` (EndpointCert, Packet), `firl-net-iroh` (new),
  `firl-node` (new), `firl-cli` (new).
- Flows: `docs/architecture/flows/sync-catch-up.md`, `send-message.md`, `meeting.md`.
- Protocol docs: `docs/protocol/wire-format.md` (kinds 15 and 16, label `firl/endpoint`), `docs/protocol/records.md`.
