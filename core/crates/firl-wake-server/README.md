# firl-wake-server

> The stateless wake-up server: opens a sealed token in memory, sends a content-free push (UnifiedPush or FCM), and forgets it.

**Consensus-critical:** no (a server; phones' group rules don't depend on it)

## Purpose
A phone whose app is closed hears nothing until it catches up (K41, ADR
0041). When a contact can't reach it, the contact posts the phone's sealed
token here, and the server wakes the phone through its push service, so it
fetches the message within seconds. It holds no data (ADR 0007, ADR 0046):
restarting it loses nothing, and its operator learns as little as possible.

## Responsibilities
- `POST /wake` (body: one token, at most 1 KiB): rate limit, open, push.
  Answers carry only a status: 204 sent, 400 not a token, 410 address gone,
  413 too large, 422 not supported / address refused, 429 limited, 502 push
  service failed. `GET /key`: the public key. Anything else: 404.
- UnifiedPush: an empty `POST` with `TTL` and `Urgency: high` (RFC 8030),
  only to `https` endpoints on public addresses (checked at DNS time and for
  written-out addresses), no redirects, no proxy, optional host list; local
  test networks with `FIRL_WAKE_ALLOW_LOCAL=1`.
- FCM HTTP v1, only with a service-account file: RS256 JWT, access token
  kept in memory, a constant high-priority data message.
- In-memory rate limit per sender network and per recipient, under keyed
  hashes (`limit.rs`).
- The binary: `keygen <file>` (0600, prints the public key), `public-key
  <file>`, `seal <public key> up|fcm <address>` (a token for testing),
  `serve` (default; settings from the environment, `docs/running.md` §4).

**Not responsible for:**
- The token format (`firl-wake`); deciding when to wake (`firl-node`).
- TLS for its own listener (a reverse proxy, K103); APNs (Phase 9).

## Public API
Library (for the binary and tests):
- `Wake::new(keys, sender, rules)`, `trusting_proxy`, `public_key`, `wake(token, from) -> Outcome`, `answer(request, peer)`; `serve(listener, Arc<Wake>)`; `Outcome` (`status()`); `MAX_BODY`, `MAX_CONNECTIONS`.
- `push`: `trait PushSender`, `PushError` (`Gone`, `NotSupported`, `Failed`), `UnifiedPush::new(Reach)`, `Senders { unified_push, fcm }`, `Reach { allow_local, hosts }`, `client(&Reach)`, `is_public(ip)`, `BoxFuture`.
- `fcm`: `Fcm::new(client, service_account_json)`, `with_fcm_url` (tests), `CredentialsError`.
- `limit`: `Limiter::new(Rules)` (`sender`, `recipient`, `held`), `Rules`, `Rule`.
- `config`: `Config::from_env`, `read_key`, `DEFAULT_LISTEN`.

## Commands / events
None (HTTP endpoints above).

## Ports
- **Uses:** none of `firl-ports`; its own `PushSender` trait (real senders, fakes in tests).
- **Implements:** the server side of `firl_ports::WakeSender`'s HTTP adapter.

## Depends on / used by
- **Depends on:** `firl-wake`. External (all already in the tree through iroh or vodozemac; MIT, Apache-2.0, ISC, BSD, CC0 or CDLA-Permissive-2.0 licences): `tokio`, `hyper` (server, http1), `hyper-util`, `http-body-util`, `reqwest` 0.13 (no default features; `rustls-no-provider`, `http2`), `rustls` 0.23 (`ring`), `webpki-roots` (Mozilla's roots), `url`, `ring` (RS256 for FCM), `base64`, `serde`, `serde_json`, `blake3` (keyed hashes), `getrandom` (the hashing key). Dev: `tempfile`.
- **Used by:** nobody in the workspace: it is a binary (phones reach it over HTTP).

## Invariants & security guarantees
- 🔒 Stores nothing, prints nothing while serving, and a restart loses nothing; the key file is only read (`the_server_writes_nothing_prints_nothing_and_a_restart_loses_nothing`); a silent panic hook. Wrong settings are named, never shown (`a_wrong_setting_is_named_but_never_shown`, `settings_are_read_and_errors_never_show_values`, `bad_fcm_credentials_are_refused_without_showing_them`).
- 🔒 Forged, garbled and oversized tokens wake nobody (`a_sealed_token_wakes_its_phone_and_nothing_else_does`).
- 🔒 Pushes are content-free (`unified_push_posts_an_empty_message_to_the_endpoint`, `fcm_gets_a_signed_access_token_once_and_a_content_free_message`).
- 🔒 It can't be made to call into its own network (`a_server_on_the_internet_refuses_to_call_into_its_own_network`, `endpoints_into_the_servers_network_are_refused`, `only_public_addresses_are_public`).
- Rate limits: per recipient whoever asks (`one_phone_is_woken_a_few_times_then_limited_whoever_asks`), per sender however many phones (`one_sender_is_limited_however_many_phones_it_wakes`), before any decryption; memory bounded (`memory_stays_bounded_and_full_buckets_are_dropped`); 🔒 the limiter holds keyed hashes, never addresses (`nothing_held_is_the_address_itself`).
- Behind a proxy the forwarded address counts, only when told (`behind_a_proxy_the_forwarded_address_is_the_sender`).
- Tokens for a retired key work while it is kept (`tokens_sealed_to_a_retired_key_work_while_it_is_kept`); a restart needs nothing but the key (`a_restarted_server_wakes_with_the_tokens_it_had_never_seen`).
- 100 wake-ups a second (`a_hundred_wake_ups_a_second_for_three_seconds`; a minute, ignored by default: `a_hundred_wake_ups_a_second_for_a_minute`).

## Errors
HTTP statuses above. At start: a message naming the wrong setting, exit code 2.

## Testing
- Unit tests in `src/limit.rs`, `src/push.rs`, `src/config.rs`.
- `tests/wake.rs`: the server in-process over HTTP with a recording sender and fake ntfy / Google services (`tests/common`; a test-only RSA key in `tests/data`), the load test.
- `tests/binary.rs`: the real binary in an empty folder (writes, prints, restart, keygen, seal).
- Run: `cd core && cargo test -p firl-wake-server`; the minute-long load test: `cargo test --release -p firl-wake-server --test wake -- --ignored`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/send-message.md`.
- ADRs: 0007, 0041, 0046.
