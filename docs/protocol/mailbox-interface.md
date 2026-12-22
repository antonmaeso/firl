# Mailbox and Relay App: spec

Status: draft spec for review (2026-12-19). A separate project from firl's chat app. Nothing is built. It states how the app interfaces with firl (section 8); firl's ADRs must change before either side builds (section 12).

Working name: **firl-mailbox**. Rename freely.

## 1. Purpose

A standalone, always-on app that a person runs on a device that stays on (Raspberry Pi, Windows PC, Mac, or a phone on a charger). It does two jobs for the people who use it:

1. **Mailbox.** Holds sealed messages for a recipient until the recipient picks them up. A sender whose recipient is away leaves the message here, so the two never need to be online at the same time.
2. **Relay.** Forwards encrypted QUIC traffic between two phones that can't reach each other directly (NAT, mobile data, strict routers).

It never sees message content, never holds keys of the people it serves, and can't send or receive as anyone.

It is **not** the chat app. It does not know what a "chat" or "group" is. It sees opaque blobs and signed tickets.

## 2. Who uses it

| Role | What they do |
|---|---|
| **Owner** | Runs the app on their device. Chooses who may use it, issues access tickets, sets limits, picks which relays their own phone uses. |
| **Friend** (member) | Owner has given them a standing ticket (see §4). Uses the mailbox and relay freely within limits. |
| **Guest** | Met by a friend, and the owner has accepted them with a ticket. Can deposit and pick up for their own slot, and use the relay. Cannot pass the access on. |
| **Stranger** | Anyone with no ticket. Can do nothing. Gets refused before any work is done. |

Only the owner issues tickets. Nobody else can create access, including guests.

## 3. Scenarios

**S1. Friend away.** Alice writes to Bob. Bob's phone is off. Alice's phone leaves the sealed message with Bob's mailbox (owner: Carol). Bob turns his phone on and picks it up from Carol's mailbox.

**S2. Relay for a friend.** Alice and Bob can't connect directly (both on mobile data behind carrier NAT). Both phones connect outbound to Carol's relay, which forwards their QUIC bytes. Carol sees who, when and how much. Content stays end to end.

**S3. Stranger introduced by a friend.** Carol meets Sam in person. Sam's phone wants to message Dan, who uses Carol's mailbox. Carol decides, in her app, to give Sam a guest ticket. Sam can now leave messages for Dan (and any other person who uses Carol's mailbox) and use Carol's relay. Sam cannot give anyone else a ticket, and cannot pass his ticket to a third person (the mailbox refuses a ticket whose chain doesn't lead to Carol).

**S4. Friend vouches.** Dan (Carol's friend) meets Sam and tells Carol "Sam is fine". Carol's app shows "introduced by Dan" beside the request. Carol still decides. A vouch is information, not access.

**S5. Spam.** A stranger without a ticket sends deposits. Refused on the first message, before any storage. A guest who floods gets rate-limited and then has their ticket revoked by the owner.

**S6. Owner away.** Owner's Pi is off. Phones can't reach the Pi. Phones keep sending through their other mailboxes (up to two per message) or wait, as the chat app does now.

**S7. Device lost or replaced.** The owner moves the mailbox to a new device with a backup of its keys. Existing tickets keep working if the mailbox identity moves; otherwise every ticket is reissued.

## 4. Access tickets

The core of "who can leave mail". A ticket is a small signed record:

```
Ticket {
  version,
  issuer:      owner identity key (the mailbox's owner)
  mailbox:     the mailbox's endpoint id (ties the ticket to this mailbox)
  holder:      the holder's identity key (person it was given to)
  kind:        Member | Guest
  introduced_by: optional identity key of a friend who vouched (information only)
  may_deposit: true
  may_relay:   true | false
  not_before, not_after,
  limits:      per-ticket limits (section 6), optional overrides
  sig:         owner's signature, label "firl-mailbox/ticket"
}
```

Rules:
- **Only the owner signs tickets.** The mailbox refuses any ticket not signed by its owner.
- **Bound to a holder.** A ticket works only from the holder's endpoint, proven on every connection. Passing it on does nothing.
- **Not transferable, not re-issuable.** Tickets carry no delegation right. There is no "share this" action in either app.
- **Revocable.** The owner posts a revocation (a signed record) to the mailbox, which drops the ticket at once and drops that holder's queued deposits from *new* senders. The owner can also revoke everything at once.
- **Expiry.** Guest tickets expire by default after 90 days. Member tickets have no fixed expiry but can be rotated.
- **Introduced-by is a label**, shown to the owner in the app. It never grants anything.

Member and guest tickets are issued only through the owner's app, after an in-person step. The owner's phone and the mailbox device pair once (see §7).

## 5. What the mailbox sees and stores

Sees:
- the holder's endpoint id on each connection (needed to check tickets);
- for each deposit: recipient slot id, sender's endpoint id (its ticket holder), blob size (rounded to the padding bucket), time;
- for each pick-up: slot id, time, number of blobs taken.

Stores:
- sealed blobs, padded to 1, 4, 16 or 64 KB, each wrapped to the recipient's mailbox key (X25519, see chat spec §8);
- tickets and revocations (signed records);
- per-holder counters for limits.

Never stores or sees: message content, sender or recipient names, contact lists, group ids, keys of people it serves, or the owner's identity key.

Retention: blobs deleted on pick-up or after 14 days; revoked ticket's blobs deleted on the next sweep. Logs are off by default and never hold content or slot ids beyond counts.

## 6. Limits (defaults, owner can change)

| Limit | Default |
|---|---|
| Per recipient slot, total held | 1 MB on a phone, 10 MB on a Pi or PC |
| Per device total | 20 MB phone, 500 MB Pi or PC |
| One sender may use at most half of a recipient's slot | yes |
| Per guest: deposits per hour | 60 |
| Per guest: bytes per day | 5 MB |
| Per member: bytes per day | 50 MB |
| Relay: concurrent streams per holder | 10 |
| Relay: bytes per day per holder | 100 MB phone, 2 GB Pi or PC |
| Blob lifetime | 14 days |
| Global refusal | when full, new deposits are refused (never old ones dropped) |

Refusing when full is part of the contract: a receipt means the blob is really held, so senders can trust receipts.

## 7. Setup, pairing and exposure

**Exposure: the device dials out.** The app keeps an outbound connection to a relay (a public iroh relay, or one run by the owner on a VPS with TLS). Clients reach the device through that relay. The home router needs no port forwarding and no public IP.

Optional direct inbound (advanced): one forwarded port with TLS. Off by default.

Never exposed to the internet: the admin UI, SSH, any HTTP page other than the relay's TLS endpoint.

**Pairing with the owner's phone.** On first start the device shows a one-time code on its screen or terminal. The owner's phone enters it (or scans it), and the two complete an encrypted handshake. The code expires in 2 minutes. The owner then approves the device as their mailbox. Pairing with a Pi (no NFC) uses the code; a computer uses the same code.

Device-side admin is local only: a CLI, and a web page bound to 127.0.0.1 or the LAN.

**Hardening checklist (must-have for release):**
- runs as its own user; no shell or admin rights beyond its data folder;
- identity and database keys stored with 0600 permissions (Pi) or the OS keystore (Windows, macOS, Android);
- database encrypted (SQLCipher, same format as firl);
- rate limits on every connection before any work;
- no content in logs; logs off by default;
- signed releases; auto-update only with signature checks;
- unattended security updates documented for Pi (Debian) and the OS.

## 8. Interface with the firl chat app

The chat app and the mailbox app are separate projects that share a small contract. The contract lives in the firl repo as a spec doc (`docs/protocol/mailbox-interface.md`) and in a small shared crate (`firl-mailbox-wire`) that both sides depend on.

### 8.1 What firl owns (chat app)
- Identity keys, endpoint keys, MetCerts, Olm/Megolm, sealed sync replies (ADR 0030).
- The EndpointCert, which now lists the relays a phone may use, in order (ADR 0043 §4).
- Deciding which mailboxes a phone deposits to, and when.
- Showing delivery states, including "held by a friend" (ADR 0042, ADR 0043 §8).

### 8.2 What the mailbox app owns
- Tickets, revocations and limits.
- Storage of sealed blobs, padding and expiry.
- Forwarding bytes for relays.
- Its own endpoint key and relay list.

### 8.3 Discovery: how a phone finds a mailbox
- The owner's phone sends a **MailboxList** to each friend over Olm: the mailbox's endpoint id, relay addresses, its mailbox key for the holder's slot (X25519), the mailbox's signed record, and up to 3 entries in preference order.
- Guests get the list only through the owner's approval (they're added after a ticket).
- Nothing is published. Mailboxes aren't discoverable (owner's decision).
- A phone may also store a list it was given by another member, but only use it when the owner's list is unavailable.

### 8.4 Wire operations (over iroh, ALPN `firl-mailbox/1`)
All packets use the same framing as firl (length prefix, versioned frame, refuse newer before parsing; ADR 0020, ADR 0033).

| Op | Sent by | Carries | Answered with |
|---|---|---|---|
| `Deposit { slot, blob, ticket }` | sender phone | sealed blob, ticket | `Receipt { blob_hash, held_until, mailbox_sig }` or `Refused { reason }` |
| `Pickup { slot, sig }` | recipient phone | signature over a fresh nonce from the mailbox | `Blobs [ {id, blob} ]`, then `Ack { ids }` |
| `Ack { ids, sig }` | recipient phone | ids picked up | `Deleted` |
| `Relay { ticket }` | phone | opens a QUIC relay stream for the peer | forwarded bytes |
| `Refused { reason }` | mailbox | e.g. `NoTicket`, `Revoked`, `Full`, `RateLimited`, `TooLarge` | — |

Reasons are short fixed codes, never free text.

### 8.5 What a receipt proves
The receipt is signed by the mailbox key and covers the blob's hash and "held until T". The sender stores it with the message. When the recipient picks up, the recipient's usual ack reaches the sender through the chat app, so the bubble moves on as now (ADR 0042). The receipt does not prove delivery; it proves the blob is held.

### 8.6 Chat app behaviour when a mailbox refuses
- `NoTicket`, `Revoked`: stop using this mailbox; tell the owner in the chat app, quietly.
- `Full`: try the next mailbox; keep the message waiting if none accepts it.
- `RateLimited`: back off, retry on the next catch-up turn (ADR 0041).

### 8.7 Relay selection in the chat app
- The phone's **Relays** screen lists mailboxes and relays it may use, from the owner's MailboxList and from friends who offered them.
- The user picks which to use and in what order. The release build still doesn't accept typed addresses unless the owner decides otherwise (ADR 0043 §1, to be amended).
- The chosen relays go into the phone's EndpointCert in order (ADR 0043 §4, spike S8).

### 8.8 Versioning
- Both sides agree on `firl-mailbox/1` in ALPN. A newer major version is refused before parsing.
- New ops are optional: a phone that doesn't know an op gets `Refused { reason: "UnknownOp" }`.
- Changes to `firl-mailbox-wire` need both projects to update before release.

## 9. Threat model

| Attacker | Goal | Defence | Not defended |
|---|---|---|---|
| Stranger (no ticket) | store or relay anything | refused before any work; ticket required | nothing, if it has a valid ticket |
| Guest | flood, reshare access, read others' mail | per-guest limits; tickets bound to holder; no reshare; revocation | a guest can still send to a recipient within limits |
| Guest who fills the slot | block a recipient | per-sender half-slot cap; global cap; refuse when full | a determined guest can fill the mailbox up to its cap |
| Mailbox operator (the owner's device) | read content | sealed blobs, padding, no keys | a modified app can log metadata |
| Mailbox operator | see who writes to whom, when, IPs | go-between hides sender where possible (chat spec) | the operator sees the rest |
| Mailbox operator | drop or refuse mail | two mailboxes per message; signed receipts | refusal is always possible |
| Relay operator | see who talks to whom, IPs | QUIC end to end | metadata |
| Network observer | see traffic patterns | padding for blobs; QUIC | QUIC blocked by SNI in some countries; not in this spec |
| Stolen device | read stored mail | SQLCipher, keys in keystore or 0600 files; full-disk encryption recommended | a stolen device with a live session |
| Former guest | keep using access | revocation; ticket expiry | a copy of an old ticket until the mailbox sees the revocation |

## 10. Platforms

| Platform | Form | Notes |
|---|---|---|
| Raspberry Pi (Debian/Raspberry Pi OS) | Rust daemon under systemd | First target. Cheapest always-on device. |
| Windows | Rust service | Runs as a service; no admin needed after install. |
| macOS | Rust binary under launchd | Notarised build. |
| Android | Foreground service while charging on Wi-Fi | Mailbox only, never relay in background. Limited by battery and OS limits. |
| iPhone | Not a mailbox (background limits). Client only. | |

## 11. Reuse from firl

- `firl-relay` plan (ADR 0043 §3): `iroh-relay` with an access check. The access check here is the ticket check.
- `firl-net-iroh`: endpoint, relays in order.
- `firl-protocol` frame and signature rules (ADR 0019, 0020).
- SQLCipher store and key handling (ADR 0025, ADR 0060).
- ADR 0046 wake-up token code, for the wake-up path only.
- `deploy/pi` (PR #89, draft) as the starting point for Pi install.

## 12. Changes needed in firl first

These go in firl's ADRs before either side builds:
1. ADR 0043: amend "only people you met" for mailboxes and relays. Ticket model replaces it.
2. ADR 0007 and PLAN §15 decision 7: a mailbox run by people exists now, held by the owner's device and guests' tickets. firl's own servers still hold nothing.
3. ADR 0080 and K161: the friends build may choose a mailbox list instead of only n0's relay.
4. A protocol ADR for `firl-mailbox-wire` ops (§8.4): consensus-critical? No, but it changes `DirectBody` (K100 still waiting on the approval card).
5. `docs/protocol/mailbox-interface.md`: the contract in §8.

## 13. Milestones

M0. Decisions (section 14) and firl ADRs (section 12) accepted.
M1. Spike: Pi reachable from two phones through an outbound relay, no port forwarding. Measure idle traffic and battery on the phone.
M2. `firl-mailbox-wire` crate: tickets, receipts, ops, test vectors (checked in both projects).
M3. Mailbox daemon on Linux: tickets, deposit, pick-up, limits, expiry, revocation, SQLCipher store. Tests for every refusal.
M4. Relay role: forward bytes for tickets holders, limits.
M5. Pairing and local admin; hardening checklist complete.
M6. firl chat app integration: MailboxList, deposit and receipt, pick-up on catch-up, Relays screen, "held by a friend" state.
M7. Windows and macOS builds.
M8. Phone mailbox (Android foreground service while charging).

Tests: every refusal code has a test; interface test vectors shared; a two-phone manual test script (like docs/manual-testing.md); a 10,000-seed property run for ticket rules, similar to firl's simulator.

## 14. Open decisions (for the owner)

1. **Guest meaning.** Is a guest someone a friend introduced (a friend's guest), or only people the owner met? The spec assumes the owner decides each guest, with the friend's vouch as information. Confirm.
2. **Guest expiry.** 90 days by default. OK?
3. **Guests' reach.** Can a guest deposit to any slot on the mailbox, or only to the friend who introduced them? The spec allows any slot on the mailbox. Confirm.
4. **Per-guest limits** (§6): are the defaults right?
5. **Relay for guests.** Yes by default, as in your scenario. Confirm.
6. **Mailbox first device.** Pi, or the owner's PC?
7. **Phone mailbox.** Include in v1, or later (M8)?
8. **Legal.** The operator holds encrypted mail for guests they can't read. Local law where the device runs is the owner's responsibility; the app should say so on setup. Confirm the wording.
9. **Name.** "firl-mailbox" or another name?
10. **Repository.** A separate repo, public, under the same owner. Confirm.

## 15. Non-goals

- Public listing or discovery of mailboxes (owner decision: not discoverable).
- Storing mail for strangers without a ticket.
- Being a chat server, group log, or wake-up server.
- Hiding QUIC from censors (a separate project; see the independence ADR).
- Mailbox-to-mailbox replication (two mailboxes per message is enough for v1).

## 16. Setup and everyday use

The goal: a friend mailbox takes no thought, and the mailbox app takes one short setup. No config files, no ports, no accounts.

### 16.1 Friend mailboxes (on the phone, no extra device)
Setup, once:
1. **You** > **Help friends reach people** (off by default). Shows the friends who may use your phone as a mailbox and relay.
2. Tap a friend, then **Accept**. Their phone is told at once. This is the same one-ask-covers-both rule as ADR 0043 §1.
3. Done. Nothing to configure, no address to type.

Everyday:
- Nothing. The phone holds mail for friends within the limits, picks up its own mail on each catch-up turn (ADR 0041), and shows only the setting and its storage used.
- A friend who stops is told at once, and their mail is deleted after its 14 days.
- The screen shows storage used per friend and "last picked up", nothing else.

Using a friend's mailbox (automatic):
- The chat app tries the first mailbox in its order; if it's refused or unreachable, it moves to the next (§8.6 of the interface).
- A message's bubble says "Waiting with a friend" once a receipt is back (ADR 0043 §8).

### 16.2 The mailbox app (always-on device)
Install, once:
1. **One download.** Raspberry Pi: one install command that checks a signature before it runs anything (the command is printed on the project's install page, and the same signature is checked by the app on start). Windows: a signed installer. Mac: a notarised app. Android: a signed APK.
2. **First start** opens a page on the device (or a terminal prompt) that shows a **six-digit code** (or QR code). Valid two minutes.
3. **On your phone**: **You** > **My mailbox** > **Pair**, then enter the code (or scan the QR). The device and phone complete an encrypted handshake and show the same four emoji on both screens (ADR 0037 style), so you confirm nothing was swapped.
4. **Set a name** (for your own list only, never shared), tap **Use as my mailbox**. Done.

Everyday:
- Starts on boot, restarts itself if it crashes, updates itself with signature checks (you're told, not asked).
- Your phone shows **My mailbox: online** or **last seen 3 hours ago**, and storage used. The device's own page is local only and shows the same.
- If the device stays offline for 24 hours, your phone says so once.

Giving friends access (tickets, §4):
1. Your phone: **My mailbox** > **Add a friend**, choose from your contacts (someone you have met).
2. The phone issues a ticket and sends it to their phone over the chat app. No code to read out.
3. To remove access: tap the friend, **Stop**. The mailbox drops the ticket at once.

Limits on the device (defaults in §6) need no setting; **Advanced** shows them, read-only unless changed.

### 16.3 What must stay simple
- No port forwarding, router or DNS steps. The device dials out (§7).
- Each step gives one clear result, and each error says what to do next in plain words, with no codes shown to users. Error codes stay in the logs.
- If the device changes address or network, nothing is needed from the user.
- Setup on a Pi takes under 10 minutes from a blank card. This is a release check, not a goal.

## 17. Exactly-once delivery across several holders

Over an unreliable network, a message can't be delivered exactly once at the transport. The goal is **at-least-once transport with effectively-once processing**: each message is shown and stored once, however many holders and retries deliver it.

### 17.1 Message identity
- Every message has an id: the hash of its signed bytes (sender's signature included). The same message sent through two holders, the go-between, or a retry has the same id.
- The chat app already stores messages by their signed bytes, so a second copy is recognised and dropped (to confirm in firl-node's store, see §17.6).

### 17.2 Rules
1. **The receiver processes a message once.** Before storing, it checks the id. A known id is acknowledged again and otherwise ignored. Processing and storing happen in one transaction.
2. **Holders deposit idempotently.** A mailbox stores `(slot, blob hash)`. A second deposit of the same blob returns the same receipt, adds no copy, and uses no extra quota.
3. **The receiver acks what it has.** Each pick-up ends with `Ack { ids }` to that holder, signed by the receiver. The holder deletes those blobs.
4. **The receiver tells every holder it knows it's delivered.** After processing, the phone sends a signed `Delivered { ids }` record to each holder that holds the message, when it next connects. Holders delete matching blobs on receipt. A holder that is never reached expires the blob after 14 days.
5. **Receivers remember delivered ids.** A phone keeps a tombstone (id only, no content) for 60 days, longer than the 14-day blob life, so a late copy is recognised and dropped.
6. **Senders stop retrying** once they have a receipt and the receiver's chat-level ack. Until then, retries are the same bytes, so they dedupe on the receiver as in rule 1.
7. **No holder can create a delivery.** Holders can't forge a `Delivered` record; only the receiver signs them, so a holder can't make a message look delivered before the receiver has it.

### 17.3 Multi-device senders and retries
- A person has one device (ADR 0006), so one sender can't race itself. Several holders, the go-between and direct sends can still deliver the same message; rules 1 and 2 make all of them harmless.
- Catch-up retries (ADR 0041) resend identical bytes, never new ones, so they never create a second message.
- If a sender edits or resends a message, that's a new message with a new id, shown as such.

### 17.4 New ops (added to §8.4)
| Op | Sent by | Carries | Answered with |
|---|---|---|---|
| `Delivered { ids, sig }` | receiver's phone | ids processed, signed by the receiver's identity key | `Deleted` |
| `Deposit` (existing) | sender | same blob twice | the same `Receipt`, no second copy |

The mailbox checks `Delivered` by the slot's identity key, which the deposit carries (hash must match the slot id). A slot's key is checked on every op.

### 17.5 Threat model additions
| Attacker | Goal | Defence | Not defended |
|---|---|---|---|
| Holder | make a message look delivered, or redeliver it | only the receiver signs `Delivered`; receipts are per blob hash | a holder can still drop mail (two holders cover it) |
| Holder or replay | deliver a message twice | id dedupe on the receiver; idempotent deposits | nothing beyond the tombstone window (60 days) |
| Stale holder | keep copies after delivery | `Delivered` on contact; 14-day expiry | a holder that never reconnects keeps copies until expiry |
| Replay of a `Delivered` | delete mail that's still undelivered | nonce per op; the id must be one the mailbox holds | — |

### 17.6 To confirm against firl
- Whether `firl-node` already dedupes by the hash of signed bytes, or by sequence number per author. The rules above assume the hash, so this must be checked before the chat-side work.
- Whether the sync protocol already stores each message once across redeliveries (it should: ADR 0022 gives one replay order).

### 17.7 Changes to the milestones (§13)
- M2 (wire crate): add `Delivered` and test vectors for duplicate deposits and duplicate messages.
- M3 (daemon): idempotent deposit; `Delivered` handling; expiry and tombstone sweep.
- M6 (chat integration): dedupe on receive; "delivered" tombstone sent on pick-up; retry only the same bytes.
