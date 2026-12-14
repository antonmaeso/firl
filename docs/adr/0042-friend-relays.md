# ADR 0042: Friends can relay for each other, by request and opt-in

- **Status:** proposed (2026-12-14; needs the user's explicit acceptance; changes PLAN.md §7 and ADR 0033 point 4 once accepted)
- **Date:** 2026-12-14
- **Consensus-critical:** no. It adds `Direct` bodies and a list of relays in `EndpointCert` (wire changes, ADR 0033); `MetCert` and the group rules don't change. The protocol version stays 1 until something ships.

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
- **Always-on devices at home** (a PC, a Pi, an old phone on a charger) make
  much better relays. firl's relays stay as the last fallback.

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
  message for someone else except members of the same group.

## Decision (proposed)

### 1. Asking and answering
- In a contact's page, **Ask to relay through them** sends a request. The
  other person sees **Relay for Sam?** with what it costs and what they will
  see (section 5), and taps **Accept** or **Decline**. Either side can
  **Stop** at any time; the other phone is told and stops using it.
- **Only between people who met** (a `MetCert` between them). There is no way
  to relay for a stranger or to offer a relay publicly.
- The request, answer and stop travel as new `Direct` bodies over Olm
  (`RelayAsk`, `RelayAnswer { yes/no, relay address if any }`, `RelayStop`),
  so only the two phones see them. They are never in a group log.
- Turning relaying off as a whole (**You** > **Relay for friends**) stops it
  for everyone at once.
- A release build never lets anyone type a relay address. A friend relay's
  address only arrives from the friend's phone, inside their answer.

### 2. Who can pass through a friend's relay
A relay forwards only between people its owner accepted. If Carol relays for
both Alice and Bob, Alice and Bob can reach each other through Carol. If
Carol relays only for Bob, Alice can't use Carol to reach Bob, and tries the
next relay. So everyone on a relay met its owner in person. (Open question
Q1 asks whether Bob's other contacts should be let through with a ticket from
Bob instead.)

### 3. Two kinds of friend relay
- **Home relay (built first).** An always-on device the owner sets up: a PC,
  a Pi, a home server. It runs `firl-relay`, which is `iroh-relay` with an
  access check that lets in only the endpoint ids its owner accepted (iroh's
  relay server can restrict who connects:
  [`Access`](https://docs.rs/iroh-relay/latest/iroh_relay/server/enum.Access.html)). The owner's phone pairs with it
  once and sends it the list when it changes. It holds no keys of the owner
  and no messages, can't send as anyone, and isn't a "device" of the person,
  so it is not the "home node" of PLAN.md §7 and needs no exception to one
  device per person.
- **Phone relay (later, after the home relay is measured).** A phone that
  agreed to relay keeps its iroh endpoint open for its friends:
  - in **wake windows**: a short window (about a minute) at each of ADR
    0041's catch-up turns, so friends' phones can line their tries up with
    them;
  - **all the time while charging and on Wi-Fi** (Android foreground service
    with its notification);
  - **never on iPhone in the background**, only while the app is open.

  A phone relay forwards live packets between two friends that can both
  reach it but not each other. Because it's behind NAT too, it still needs a
  reachable relay (a home relay or firl's) to be found; it only takes load
  off them. Whether a phone relay may also **hold** sealed packets until the
  receiver wakes (store and forward) is open question Q2: that would change
  decision 7.

### 4. Which relay is tried
1. **Direct**, as now.
2. **Friend home relays** the phone may use, in the order the owner of the
   receiving phone put them.
3. **Friend phone relays** that are in a window or charging.
4. **firl's relays**, always last, always there.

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
- Home relay: a port forward (or IPv6) and a few MB a day.
- Phone relay: wake windows on mobile data, the rest on Wi-Fi only. A daily
  cap (open question Q5) after which it stops for the day. Battery use is
  measured before phone relays ship (with K39).
- A relay can serve at most a set number of friends (Q5).

### 7. Censorship resistance (a side effect, not a goal yet)
Relays on many home connections that change their address are much harder to
block than a few firl servers; Tor's Snowflake works on the same idea. Friend
relays get one important part right: **they are found through people met in
person and through sync, not through a server that can be blocked.** But
this ADR doesn't make firl censorship resistant, because:
- **Traffic must look like ordinary HTTPS.** `iroh-relay` runs over TLS (on
  443 if the owner wants), but the direct QUIC between phones doesn't, and
  China's firewall blocks QUIC by its SNI since 2024 ([Zohaib et al.,
  USENIX Security 2025](https://www.usenix.org/conference/usenixsecurity25/presentation/zohaib)).
- **Wake-ups:** FCM isn't reachable in mainland China; APNs works but is one
  company's service and can be made unreliable.
- **The app itself:** app stores can remove it in a country (Apple has done
  so in China for others), and Google Play isn't there; people would need
  to sideload it.
- firl's relays and the wake-up server remain easy to block.

Open question Q4 asks whether censorship resistance should become a goal.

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
- **A friend's home device as a full "home node"** holding group data
  (PLAN.md §7). Stronger (it could answer syncs), but needs an exception to
  one device per person; still v2.

## Consequences
- Good: fallback traffic can avoid firl entirely; relays spread across
  people's homes; firl's relay costs drop; fits the "friends in real life"
  idea: the people you met carry your messages.
- Bad / costs:
  - Friends who relay see metadata about you (section 5).
  - Phone relays use battery and data, and are only reachable part of the
    time; they help less than they seem to (they're behind NAT too).
  - A home relay needs a port forward or IPv6, which many people can't set up.
  - More code: `firl-relay`, pairing it with a phone, the relay list in the
    cert, choosing relays, the ask/accept screens.
  - An unreliable friend relay slows connections, so tries must time out
    fast and fall through to the next.
- Follow-up work: spike S8; ROADMAP 2.9 (home relays) and 5.9 (phone
  relays); threat model row; manual test cases when built.

## Open questions for the user
- **Q1. Who may pass through a relay?** (a) Only people its owner accepted
  (recommended: everyone on it met the owner). (b) Also anyone the requester
  gives a signed ticket to: more useful, but strangers to the owner use their
  connection.
- **Q2. May a friend's phone hold sealed messages until the receiver wakes
  (a small mailbox among friends)?** This is where intermittent phone relays
  help most, but it changes decision 7 (ADR 0007). Recommended: not in the
  first step; decide after the friends test shows how long messages wait.
- **Q3. Order of building.** Recommended: home relays first (2.9), phone
  relays after battery is measured (5.9). Or both together.
- **Q4. Is censorship resistance a goal?** Recommended: not for launch, but
  keep designs that don't rule it out (no central directory). If yes, it
  needs its own ADR: HTTPS-looking transport, wake-ups without FCM, and
  distribution outside the stores.
- **Q5. Limits:** recommended defaults of 10 friends per phone relay, 50 per
  home relay, 100 MB a day on a phone, changeable in settings.
- **Q6. Pairing a home relay with its owner's phone.** A Pi has no NFC.
  Recommended: `firl-relay` shows a one-time code (QR in the terminal, or
  typed), checked inside an encrypted handshake, like ADR 0038's one-way QR.

## Affected modules, flows and docs
- Modules: `firl-protocol` (`EndpointCert` relay list, `DirectPlain` relay
  bodies), `firl-net-iroh` (relay list, trying relays in order),
  `firl-node` (relay grants), new `firl-relay` binary, `firl-ffi`,
  `:domain`, `:feature-settings`, `:feature-contacts`, `:platform-android`
  (foreground service while charging).
- Flows: new `docs/architecture/flows/relay-for-a-friend.md` when built.
- Protocol docs: `docs/protocol/records.md`, `docs/protocol/wire-format.md`
  when built.
- Also: PLAN.md §7 and §15, ROADMAP.md (S8, 2.9, 5.9), `docs/threat-model.md`.
