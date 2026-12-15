# ADR 0046: Wake-up tokens and the wake-up server

- **Status:** proposed. The token format, the server, the `WakeSender` port and the phone's side in `firl-node` are built (roadmap 2.4). **Handing tokens to contacts over the network (decision 2) waits for the user's approval**, because it adds a pairwise message kind to `firl-protocol`, which is consensus-critical.
- **Date:** 2026-12-14
- **Consensus-critical:** no for the token, the server and when to wake (only a phone and the server read a token; nothing in a group depends on it). Decision 2 adds a variant to `DirectBody` in `firl-protocol`: see there.

## Context
ADR 0007 decided a stateless wake-up server with sealed tokens; PLAN.md
(§ "The wake-up server") sketches it. With the app closed, messages wait up
to 15 minutes or more (K41, ADR 0041). The user's goals: the internet safer
and less in the hands of big companies, so **UnifiedPush (e.g. ntfy) is
first-class and FCM optional**; the server stores nothing; it learns as
little as possible about who wakes whom. Android first; APNs later. What
was still open: the token's bytes, how contacts get it, when a phone wakes
someone, the rate limit without knowing senders, logging, and the server key.

## Decision
1. **Token format** (crate `firl-wake`). The phone's push address — a
   UnifiedPush endpoint URL or an FCM registration token (APNs reserved) —
   sealed to the server's X25519 public key with **HPKE** (RFC 9180, base
   mode, X25519 + HKDF-SHA256 + ChaCha20-Poly1305; the `hpke` crate already
   in the tree through vodozemac), info `firl/wake-token/1`.
   `"FW" ‖ version 1 ‖ key id (first 4 bytes of the server key) ‖ encapsulated key (32) ‖ ciphertext`,
   the header as associated data. The plaintext `kind ‖ length ‖ address`
   is zero-padded to 512 bytes, so **every token is 567 bytes**: its size
   doesn't tell UnifiedPush from FCM. Opening checks the padding, the kind
   and the address's characters; anything else is refused. Each sealing
   uses a fresh key, so **each contact gets different bytes** and two
   contacts can't tell they hold the same phone's token. Contacts can't
   read it.
2. **Handing it over** (*needs approval*). Over the existing pairwise Olm
   session, as a new `DirectBody::WakeToken { sealed }`, sent to every
   contact when the address changes, to a new contact after meeting, and
   to anyone whose token came back "gone". A phone keeps a token only from
   a contact, only if it has a token's shape, newest wins, and drops it when
   it removes that contact. Phones that don't know the variant fail to
   decode it and ignore it, as they ignore any message they can't read, so
   the protocol version can stay 1; but it is still a change to a
   consensus-critical crate (CLAUDE.md), so it isn't made yet (K100).
   Until then `Node::wake_token_for` / `Node::accept_wake_token` move tokens
   by hand (tests, a later dev path).
3. **When a phone wakes someone.** Only when it has **news** for a contact
   it can't reach: a poke after a message, a group change or a key share
   fails (`Driver::flush`, which also runs for queued messages, ADR 0042).
   At most once per contact per 60 s (`WAKE_GAP_SECS`): one wake-up makes
   their app catch up on everything. Retries, start-up pokes and catch-up
   never wake anyone, so opening the app doesn't wake every contact. A
   `Gone` answer drops the token. The port is `firl_ports::WakeSender`.
4. **The server** (`firl-wake-server`, a binary). `POST /wake` with the token
   as the body (at most 1 KiB); `GET /key` gives the public key. Answers
   carry no body: 204 sent, 400 not a token, 410 address gone, 422 kind not
   supported or address refused, 429 limited, 502 push service failed.
   - **UnifiedPush** (always on): an empty `POST` to the endpoint with
     `TTL` and `Urgency: high` (RFC 8030). No Google or Apple service is
     involved; the phone picks its distributor (ntfy, self-hosted or not).
   - **FCM HTTP v1** (only with a service-account file): an RS256-signed
     JWT traded for an access token kept in memory, then a high-priority
     data message with the constant `{"firl": "wake"}`.
   - Senders sit behind a trait (`PushSender`), so tests use fakes.
   - **Against misuse as a proxy:** anyone can seal any URL to the public
     key, so endpoints must be `https`, without user info, and resolve only
     to public addresses (checked at DNS time and for written-out
     addresses); no redirects, no proxy, 10 s timeouts. An optional host list
     narrows it further. A test network can allow `http` and local
     addresses (`FIRL_WAKE_ALLOW_LOCAL=1`, devnet's ntfy only).
5. **Rate limit, in memory only.** Token buckets per **sender network**
   (IPv4 address or IPv6 /64; default 60 at once, then 10/s) and per
   **recipient** (the opened address, so every contact's copy counts
   together; 3 at once, then one per 20 s). Both are keyed BLAKE3 hashes
   under a key made at start and never written, cut to 16 bytes; a refilled
   bucket is dropped, at most 200 000 per kind. The sender check comes
   before opening the token, so a flood costs no decryption. Senders aren't
   identified otherwise: no account, no signature, no firl identity in the
   request. Limits are settings, e.g. for a test network behind one address.
6. **Logs: nothing.** No request log, no error log, no logging crate set up,
   and a silent panic hook (a panic message could hold request data). Only
   a wrong setting at start is printed, by name, never its value. A reverse
   proxy in front (for TLS) must have its access log off; `X-Forwarded-For`
   is trusted only with `FIRL_WAKE_TRUST_PROXY=1`. No files are written; the
   key file is only read.
7. **The server key.** Made with `firl-wake-server keygen <file>` (file
   0600, public key printed). The app has the server's URL and public key
   built in (dev builds: settings), and `GET /key` shows it to operators.
   **Rotation:** start the server with the new key as `FIRL_WAKE_KEY` and the
   old one in `FIRL_WAKE_OLD_KEYS`; ship the new public key in an app
   update, which re-seals and re-sends its token to every contact (with
   decision 2); after a grace period (e.g. 60 days) drop the old key. A
   token for a dropped key gets 400, and the phone is then woken only by
   catching up (ADR 0041) until its contacts have its new token. The key id
   only picks which key to try.

## Alternatives considered
- **Libsodium sealed boxes / own X25519 + AEAD:** HPKE is the standard
  shape of the same thing, is already compiled in, and has test vectors.
- **Tokens in the clear (the server keeps a table):** the server would hold
  every phone's push address: a database, against ADR 0007.
- **FCM only:** simpler, but every wake-up would go through Google; with
  UnifiedPush a person can avoid Google entirely.
- **Authenticate senders (signed requests):** stops strangers from using
  a stolen token, but tells the server who wakes whom, which is what it
  must not learn. A stolen token can only cause rate-limited empty pushes.
- **Waking on every failed retry:** wakes contacts again and again while
  they're asleep, and everyone at each app start.
- **Token in the `EndpointCert` or the meeting code:** signed, so
  consensus-critical as well; and the address changes more often than the
  cert.

## Consequences
- Good: a sleeping phone hears within seconds instead of up to 15 minutes
  (K41), through a distributor of the person's choice; the server holds
  nothing and a restart loses nothing; contacts can't read tokens or link
  them.
- Bad / costs:
  - The server sees, for a moment in memory, a push address and the
    sender's IP address: it could learn who wakes whom if its operator
    changed the code. Mitigations: open source, the push service already
    knows the address, senders could come through a relay later.
  - Someone holding a token can make empty pushes to that phone, limited
    per recipient; a removed contact keeps it until the address changes
    (K102).
  - FCM needs a Firebase project and a credentials file on the server; the
    credentials belong to the app's publisher (ROADMAP: transfer before
    launch).
  - The dev APK can't use it yet: the app side (UnifiedPush receiver, FFI,
    HTTP `WakeSender`) is K101.
- Follow-up work: approval and implementation of decision 2 (K100); the
  Android side (K101); APNs and the iPhone (Phase 9; kind 3 reserved);
  devnet compose with ntfy (roadmap 2.7).

## Affected modules, flows and docs
- Modules: `firl-wake` (new), `firl-wake-server` (new), `firl-ports`
  (`WakeSender`, `MemoryWakeSender`), `firl-node` (push address, contacts'
  tokens, `Driver::set_waker` / `wake`); `firl-protocol` with decision 2.
- Flows: `docs/architecture/flows/send-message.md`.
- Protocol docs: `docs/protocol/wire-format.md` (wake-up tokens).
- Other docs: `docs/running.md`, `docs/threat-model.md`,
  `docs/known-issues.md` (K100–K103), `docs/manual-testing.md`.
