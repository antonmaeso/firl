# ADR 0043: Friends relay and hold mail for each other, by request and opt-in

- **Status:** accepted (the user, in the chat: the whole of it on 2026-12-20, the new `Direct` body on 2026-12-22; revised 2026-12-18 after the answers to Q1, Q3, Q5 and Q6: phones only, no home relays). Changes PLAN.md §7, PLAN.md §15 decision 7, ADR 0007 (partly superseded: friends' devices may hold mail, firl's servers still hold nothing) and ADR 0033 point 4. Mailboxes (section 8) are built in the core; relaying live traffic (sections 3 and 4) isn't yet
- **Date:** 2026-12-14; updated 2026-12-19
- **Consensus-critical:** no. It adds `Direct` bodies, a list of relays in `EndpointCert` and mailbox packets (wire changes, ADR 0033); `MetCert` and the group rules don't change. The protocol version doesn't change (it is 2 since ADR 0063): a phone that doesn't know the new `Direct` body acks and drops it, and refuses the new packets, so it simply has no mailbox.

## Update 2026-12-19 (supersedes the 2026-12-18 answers where they differ)

The user's answers of 2026-12-18 and 2026-12-19 change the points below. Where this update and the rest of the ADR disagree, this update wins.

1. **Relays and mailboxes are a separate, standalone app** (working name `firl-mailbox`), not only phones. It runs on an always-on device: a Raspberry Pi, a Windows PC, a Mac, or a phone on a charger. Its design is in the mailbox app spec.
2. **Home relays are in scope**, including a Raspberry Pi. This replaces the 2026-12-18 "phones only, no home relays" answer. The device dials out to a relay, so no port forwarding is needed. Pairing is a one-time code shown on the device, checked in an encrypted handshake.
3. **Strangers may use a mailbox, but only with a ticket from its owner.** Replaces "only people you met" in sections 1 and 2. Tickets are signed by the owner only, bound to one person's device, not transferable, and revocable. A friend can vouch for someone, but the vouch only shows as a label. A guest can leave mail and use the relay, but can't pass access on.
4. **Mailboxes are not discoverable.** Owners share a mailbox with the people they choose, through a MailboxList over Olm. Nothing is published.
5. **Delivery is exactly once in effect.** Each message has an id (the hash of its signed bytes). Receivers drop known ids, mailboxes store each blob once, and receivers send a signed `Delivered` record so holders delete their copies (mailbox spec, section 17).

Still true: firl's servers hold nothing; holders can't read mail; mail is sealed and padded; the sender gets a signed receipt; a full mailbox refuses rather than drops; the sender is hidden behind a go-between when one is online (section 8).

## Context
Phones talk directly whenever they can (iroh hole punching). When they can't,
iroh sends the QUIC bytes through a relay, which forwards them and can't
read them. Release builds use firl's own `iroh-relay`s for this (PLAN.md §7),
including to finish a meeting after the touch (ADR 0037, ADR 0038). Choosing
another relay, such as a Raspberry Pi, is a dev-only setting (ADR 0040).

The user wants people to be able to relay for their friends instead, because
it fits a peer-to-peer app better than depending on firl's servers. Points
agreed in the chat on 2026-12-14:

- **Relays are rarely used.** Most of the time peers connect directly, so the
  real cost of being a relay is staying reachable (battery, background
  limits), not traffic.
- **Asked, not assumed.** A friend asks to use you as a relay; you accept,
  decline, or later revoke it.
- **Only people you met in person, always.** The user confirmed this.
- **Phones run on battery**, so a phone relays in short windows, and all the
  time only while charging on Wi-Fi.
- **Always-on devices at home** (a PC, a Pi, an old phone on a charger) would
  make better relays, but the user doesn't want to run one (2026-12-18, Q3):
  friends' phones do the job, and iroh's public relays or firl's
  stay as the fallback for connecting.

Limits that shape the design:

- **An `iroh-relay` needs an address others can reach** (a public IPv4 port
  or open IPv6, and TLS). Phones on mobile data are almost always behind
  carrier NAT, so a phone can rarely *be* an `iroh-relay`. A home device can,
  after a port forward on the router, or over IPv6.
- **A phone in the background can't stay reachable for long.** Android limits
  background work more with each version (ADR 0041 runs every 15 minutes
  with WorkManager); a foreground service keeps a permanent notification and
  has time limits for some types. **An iPhone can't relay in the background
  at all**: it only runs briefly when woken.
- **A phone's relay is in its signed `EndpointCert`** (ADR 0033), and today
  that's one relay (ADR 0040 explains why it's fixed). Contacts look for the
  phone there.
- **No mailbox (ADR 0007, PLAN.md §15 decision 7).** Today nobody holds a
  message for someone else except members of the same group, so a message
  between two phones that are never online at the same time waits.

Later on 2026-12-14 the user answered the mailbox question: **friends should
hold mail for each other**, so people don't always need to be online. The
sender should see that a message is being held. The friend holding it
shouldn't know they are doing it, nor be able to read it, and nobody should
have to store too much (section 8).

## Decision

### 1. Asking and answering
- In a contact's page, **Ask to relay through them** sends a request. The
  other person sees **Relay for Sam?** with what it costs and what they will
  see (section 5), and taps **Accept** or **Decline**. Either side can
  **Stop** at any time; the other phone is told and stops using it.
- **Only between people who met** (a `MetCert` between them). There is no way
  to relay for a stranger or to offer a relay publicly.
- The request, answer and stop travel as one new `Direct` body over Olm
  (`DirectBody::Relay(RelayNote)`: `Ask`, `Answer { mailbox key if yes }`,
  `Stop`, and `Mailbox(MailboxList)` of section 8; a relay address comes with
  relaying live traffic), so only the two phones see them. They are never in a group log.
- Turning relaying off as a whole (**You** > **Relay for friends**) stops it
  for everyone at once.
- A release build never lets anyone type a relay address. A friend relay's
  address only arrives from the friend's phone, inside their answer.

### 2. Who can pass through a friend's relay
A relay forwards only between people its owner accepted. If Carol relays for
both Alice and Bob, Alice and Bob can reach each other through Carol. If
Carol relays only for Bob, Alice can't use Carol to reach Bob, and tries the
next relay. So everyone on a relay met its owner in person. (The user
chose this over tickets from Bob for his other contacts, Q1, 2026-12-18.)

### 3. Friends' phones relay; no home relays
Decided by the user on 2026-12-18 (Q3): **phones only.** Messages are short
text, so a phone's mailbox only needs a few MB, and nobody has to run a Pi
or a PC at home as a router. A phone that agreed to relay keeps its iroh
endpoint open for its friends:
- in **wake windows**: a short window (about a minute) at each of ADR
  0041's catch-up turns, so friends' phones can line their tries up with
  them;
- **all the time while charging and on Wi-Fi** (Android foreground service
  with its notification);
- **never on iPhone in the background**, only while the app is open.

A phone relay forwards live packets between two friends that can both reach
it but not each other. Because it's behind NAT too, it is found through the
public relay it uses (iroh's or firl's); it only takes load off them. Its
main job is holding mail (section 8).

**Home relays are not planned.** An always-on `firl-relay` at home (a PC or
Pi, iroh-relay letting in only the endpoint ids its owner accepted) would be
online all the time and would reach phones without any public relay, but it
needs a port forward or IPv6 and someone willing to run it. It stays a later
idea (ROADMAP §14), and Q6 (pairing one with its owner's phone) falls away
with it.

### 4. Which relay is tried
1. **Direct**, as now.
2. **Friend phone relays** that are in a window or charging.
3. **The public relay** (iroh's or firl's), always last, always there.

To make this work, **`EndpointCert` carries a short list of relays** (say up
to 4) instead of one, in order. The phone keeps a connection to the first
one that works (its "home" relay in iroh's words), and contacts try the list
in order. Whether iroh can do this cleanly (one endpoint, several relays,
switching without a new cert) is spike S8. If not, the phone puts only its
current relay in the cert and re-sends the cert to contacts over Olm when it
changes (ADR 0033 already allows that).

### 5. What a friend relay can see (shown when asking and accepting)
- **Never the content.** The bytes are QUIC between the two phones, and the
  content is also Olm/Megolm encrypted (ADR 0024, ADR 0030).
- **Who talks to whom, when, how much, and from which IP address,** for the
  traffic it carries. firl's relays see the same, but only as endpoint ids.
  A friend knows whose endpoint ids those are, because they met everyone who
  uses their relay. The accept screen says so in plain words: "Carol will be
  able to see when you and your friends who also use Carol talk, but not what
  you say."
- **Mitigation:** traffic only goes through a relay when a direct connection
  failed, so a relay sees a small part of it. No padding or cover traffic.

### 6. Costs and limits for the person relaying
- Phone relay: wake windows on mobile data, the rest on Wi-Fi only. A daily
  cap (open question Q5) after which it stops for the day. Battery use is
  measured before phone relays ship (with K39).
- A relay can serve at most a set number of friends (Q5).

### 7. Not controlled by big companies, and hard to censor (a goal)
The user stated the project's goal on 2026-12-14: **make the internet safer
and not controlled by big companies** (PLAN.md §1, goal 7). That makes
resistance to blocking a goal, not a side effect, and it is why friend
relays and mailboxes matter: they take firl's servers, and the companies
behind push and stores, out of the path wherever friends can do the job.

Relays on many home connections that change their address are much harder to
block than a few firl servers; Tor's Snowflake works on the same idea. Friend
relays get one important part right: **they are found through people met in
person and through sync, not through a server that can be blocked.** This
ADR alone doesn't get there; what's still missing, for a follow-up ADR:
- **Traffic must look like ordinary HTTPS.** `iroh-relay` runs over TLS (on
  443 if the owner wants), but the direct QUIC between phones doesn't, and
  China's firewall blocks QUIC by its SNI since 2024 ([Zohaib et al.,
  USENIX Security 2025](https://www.usenix.org/conference/usenixsecurity25/presentation/zohaib)).
- **Wake-ups:** FCM isn't reachable in mainland China; APNs works but is one
  company's service and can be made unreliable.
- **The app itself:** app stores can remove it in a country (Apple has done
  so in China for others), and Google Play isn't there; people would need
  to sideload it.
- firl's relays and the wake-up server remain easy to block, and firl
  itself is a company: the app should keep working if firl's relays are
  gone (friends' relays and mailboxes only).

So the follow-up ADR covers: relay traffic that looks like ordinary HTTPS;
wake-ups without FCM or APNs (UnifiedPush on Android, already planned;
friend mailboxes make missed wake-ups matter less); a build outside the
stores (a signed APK, F-Droid); and a setting to work without firl's relays.

### 8. Friend mailboxes: friends hold sealed mail
When Alice's phone can't reach Bob's, it leaves the message with a friend of
both who is online, and Bob picks it up when he comes back.

- **Who holds Bob's mail.** The same friends who agreed to relay for Bob
  (section 1): one ask covers both, so there is no second prompt (the user
  chose this, Q7). Bob's
  phone picks up to 3 of them, phones that are often online first, and tells his contacts over Olm (`MailboxList`). A phone
  only accepts connections from people its owner met (ADR 0033), so **a
  holder has always met Bob and whoever hands it the mail**.
- **What is left there.** The message as it would have been sent (an Olm
  `Direct`, or a sync reply already sealed to Bob, ADR 0030), sealed once
  more to a **mailbox key** of Bob's (X25519, only for this, sent to his
  contacts with the list), and padded to a fixed size (1, 4, 16 or 64 KB).
  The holder sees an opaque blob of a standard size for Bob's slot. It
  can't read it, can't tell a message from a delivery ack or a key share,
  and can't see Olm headers or Alice's keys inside.
- **Hiding the sender, when possible (the user wants this, Q9).** Alice
  doesn't hand the mail to the holder herself. She gives it to a
  **go-between**: another friend of hers who is online and has met the
  holder. Alice seals the deposit to the holder (only the holder can open
  the outer layer, which names Bob's slot), and the go-between passes it on
  without being able to open it.
  - The **holder** sees the go-between, not Alice: "someone left something
    for Bob through Dan".
  - The **go-between** sees that Alice sent something to the holder, but not
    for whom, nor what.
  - Only the holder and the go-between **together** can tell Alice wrote to
    Bob.
  - Alice asks her online friends in turn "can you reach this holder?"; a
    friend who never met the holder says no. Alice learns a little about who
    her friends know, only about Bob's holders.
  - The go-between counts against a holder's per-sender limit in Alice's
    place, so the limit is per go-between.
  - **If no go-between is online, Alice hands it over herself**, and that
    holder sees it came from her ("if possible"). This also answers some of
    Q8: Alice can now reach a holder of Bob's she never met, through a
    friend who did.
  - Bob isn't hidden: he picks up from his own slot with his own endpoint.
- **The sender sees it.** The holder answers a deposit with a
  receipt ("held until T") over the sealed blob, passed back
  through the go-between; Alice checks it. (Changed 2026-12-22: first
  planned as a signature by the holder's identity key. That key works only
  within minutes of an unlock (ADR 0060), so a phone in a pocket could
  never have kept mail. The receipt is now a keyed hash with a one-time
  secret that Alice seals into the deposit: only she and the holder know
  it, so the go-between still can't forge one. It proves nothing to third
  parties, which nobody needs.) Alice's bubble then gets its own look among the
  delivery colours (ADR 0042): not yet with Bob, but safe with a friend;
  tapping it says "Waiting with a friend until Bob is back". Alice sees
  which friend, because she chose them; nobody else does. When Bob's
  phone has it, his usual ack reaches Alice, directly or through her own
  mailbox, and the bubble moves on as now.
- **Picking up.** At start and at each catch-up turn (ADR 0041), Bob's phone
  asks its holders for its slot, takes everything, acks, and the holder
  deletes it. Bob drops copies he already has (Olm refuses replays; the
  same message left with two holders is kept once).
- **The holder doesn't see it in the app.** No list, no names, no count, no
  notification; the stock app keeps no log of deposits or pick-ups. The only
  thing shown is the relay setting itself and its storage limit. Held mail
  lives in the encrypted database (SQLCipher) on the phone, and is deleted when picked up or
  expired.
  (Added 2026-12-22, asked for by the user: **dev builds** do keep the last
  200 steps in memory and show them in a "Mailbox monitor", to see how
  mailboxes are used while testing: people, sizes and times, never content.
  The release library doesn't contain it, `scripts/check-test-codes.sh`.)
- **Limits, so nobody stores too much** (the user, 2026-12-18, Q5: messages
  are short text, so a few MB is enough, set in the app):
  - **only text is held**: messages, acks and key shares; no photos or
    files. A message is at most **150 words** (and 1,500 characters; the
    user, 2026-12-18), so it usually fits the 1 or 4 KB padding size;
  - **the holder sets the total in Settings** (default 5 MB, from 1 to
    50 MB); each friend gets at most 1 MB of it (about 1,000 short texts);
  - one sender (or go-between) may use at most half of a friend's slot, so
    one chatty friend can't fill it;
  - **14 days**, then it's deleted;
  - **when full, new mail is refused, never old mail dropped**: Alice gets no
    receipt, tries Bob's next holder, and otherwise keeps it waiting, so a
    receipt stays true.
- **Two holders when possible.** Alice leaves the message with up to 2 of
  Bob's holders, so one being offline or dropping it doesn't lose it.
- **firl's servers still hold nothing.** The wake-up server stays stateless
  (ADR 0007); only friends' devices hold mail.

**What a holder unavoidably learns** (stated on the relay screens, with
section 5): its device can't avoid seeing that **someone it met left
something for Bob** (Alice herself, or the go-between in her place), how big (rounded up to the padding size), when, and **when Bob picked
it up**: it needs to know whose slot it is to keep the limits, and whoever
connects to it does so with their own endpoint. It learns nothing about content,
nor whether it was a message, an ack or a key. The stock app doesn't show or
keep this, but **a modified app on the holder's phone could record it.** A
holder can also **refuse or lose mail**; Alice then sees a receipt but no
delivery, and the second holder covers it.

Why not hide who it's for: rotating, unlinkable slot names would hide the
recipient only until pick-up, when Bob's endpoint asks for them, and would
make the per-friend limits impossible. The sender is hidden by the
go-between instead, when one is online.

## Alternatives considered
- **Keep firl's relays only (today's plan).** Simplest, but every fallback
  connection depends on firl, and firl sees every fallback connection.
- **Relay for anyone (volunteer relays, like Snowflake).** More relays, but
  strangers on your connection, and against "only people you met".
- **Every phone relays for every contact, automatically.** No asking, but
  people pay in battery and data for something they didn't choose, and their
  friends see metadata they didn't agree to share.
- **Only group members relay (already true at the sync layer).** Helps
  groups, not 1-to-1 chats or meetings, and needs a member awake.
- **A mailbox on firl's servers** (the alternative ADR 0007 rejected): always
  online and simple, but firl would hold everyone's mail and see who writes
  to whom.
- **Holders that can't tell whose mail it is** (rotating slot names): see
  section 8; it leaks at pick-up anyway and breaks the limits.
- **A friend's home device as a full "home node"** holding group data
  (PLAN.md §7). Stronger (it could answer syncs), but needs an exception to
  one device per person; still v2.

## Consequences
- Good: messages reach people who are never online at the same time as the
  sender, without any server holding them; fallback traffic can avoid firl entirely; relays spread across
  people's homes; firl's relay costs drop; fits the "friends in real life"
  idea: the people you met carry your messages.
- Bad / costs:
  - Friends who relay see metadata about you (section 5).
  - Phone relays use battery and data, and are only reachable part of the
    time; they help less than they seem to (they're behind NAT too).
  - With no home relays, mail only moves when phones' windows meet, so it
    is slower than with an always-on holder.
  - More code: the relay list in the cert, choosing relays, the ask/accept screens.
  - An unreliable friend relay slows connections, so tries must time out
    fast and fall through to the next.
  - Holders see who writes to whom and when (section 8), and phones give up
    some storage (capped).
  - Phone holders are only online in windows; mail only moves when the
    sender's, holder's and receiver's windows meet (best when a holder is
    charging on Wi-Fi).
  - ADR 0007's "no mailbox" changes for friends' devices; firl's servers
    still hold nothing.
- Follow-up work: the independence ADR (section 7); spike S8; ROADMAP 5.9 (phone relays and mail); threat model row; manual test cases when built.

## Open questions for the user
- **Q1. Who may pass through a relay? Answered (a) by the user
  (2026-12-18):** only people its owner accepted, so everyone on it met the
  owner. No tickets.
- **Q2. Mailboxes among friends: answered yes by the user (2026-12-14),**
  designed in section 8.
- **Q3. Order of building. Answered by the user (2026-12-18): phones only,**
  no home (Pi) relays (section 3).
- **Q4. Is censorship resistance a goal? Settled by the project's goal
  (2026-12-14): yes.** Section 7; the rest goes in a follow-up ADR.
- **Q5. Limits. Answered by the user (2026-12-18):** text only, a few MB,
  set in the app (section 8: default 5 MB in total, 1 MB per friend, 14
  days). Friend and data caps for phone relays: 10 friends per phone, 100 MB
  a day, measured in spike S8.
- **Q6. Pairing a home relay with its owner's phone: not needed,** since
  there are no home relays (the user, 2026-12-18).
- **Q7. One ask for relaying and holding mail: answered yes by the user
  (2026-12-14).** "Help Bob reach people while he's away" covers both.
- **Q8. When Alice met none of Bob's holders: answered by the user
  (2026-12-14).** Through a go-between who met one of Bob's holders
  (section 8, the same path that hides the sender); if none is online, the
  message waits as today.
- **Q9. Hiding the sender from the holder: answered "if possible" by the
  user (2026-12-14).** Section 8: through a go-between when one is online,
  directly otherwise.

## Affected modules, flows and docs
- Modules: `firl-protocol` (`EndpointCert` relay list, `DirectPlain` relay
  and mailbox-list bodies, `Packet` deposit/pick-up/receipt), `firl-ports` and `firl-store-sqlcipher` (held mail), `firl-net-iroh` (relay list, trying relays in order),
  `firl-node` (relay grants), `firl-ffi`,
  `:domain`, `:feature-settings`, `:feature-contacts`, `:platform-android`
  (foreground service while charging).
- Flows: new `docs/architecture/flows/relay-for-a-friend.md` and
  `docs/architecture/flows/friend-mailbox.md` when built;
  `docs/architecture/flows/send-message.md` (the "held" state).
- Protocol docs: `docs/protocol/records.md`, `docs/protocol/wire-format.md`
  when built.
- Also: PLAN.md §7 and §15, ROADMAP.md (S8, 5.9), `docs/threat-model.md`.
