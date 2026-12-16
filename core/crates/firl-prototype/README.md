# firl-prototype

> The first working prototype of the firl rules, kept as a reference and test bed until Phase 1 replaces it with the real crates.

**Consensus-critical:** no (prototype only; never shipped). Its rules move into `firl-rules` / `firl-protocol` in Phase 1.

## Purpose
Proves the core ideas with a phone simulator: in-person MetCerts, the
"everyone in a group has met everyone" rule, parent approvals, signed and
numbered messages, and first-responder catch-up sync.

## Responsibilities
- MetCert exchange (QR + Bluetooth, simulated), group rules, guardian approvals.
- An in-memory phone simulator that drives the sync planner (in `firl-engine` since 1.8).

**Not responsible for:** the group rules themselves (since 1.4 they are in
`firl-rules`; `Replica` wraps `firl_rules::Group`), encryption itself (since 1.6 in
`firl-engine`; each simulated phone holds a `Sessions`), real
networking, storage, real hardware keys (it signs through `DeviceSigner` with
the dev-only `SoftwareSigner`). Recovery is simulated: a lookup among reachable phones stands in for the `MovedNotice` directory (roadmap 2.5).

## Public API
- `identity`: `Identity` (`generate`, `from_signer`, `sign`, `envelope(group, seq, deps, sent_at, body)`, `approve(child, contact, now)`, `unfriend(other, now)`), `PublicId` (= `firl_types::PublicKey`)
- `metcert`: `Exchange`, `QrPayload`; re-exports `MetCert`, `CertBody` from `firl-protocol`
- `guardian`: `link`; re-exports `GuardianCert`, `GuardianBody`, `Approval`
- `message`: re-exports `Envelope`, `Body`, `GroupId`

The record types live in `firl-protocol::records` (moved there in roadmap 1.3); this crate keeps the meeting exchange, the group rules, sync and the simulator.
- `group`: `Proofs` (MetCerts, guardian links, approvals, recovery certs and carried key changes a phone hands over), `Replica` (one phone's copy of a group over `firl_rules::Group`: `rules_mut`, `create`, `add`, `current_key`, `compose` (checked on a copy first; dated no earlier than the latest message seen, ADR 0027), `forge` (unchecked, for cheat tests), `insert`, `status`, `outcome`, `has`, `rules`), `Reject` (mapped from `firl_rules::Reject`), `Status`, `Outcome`
- `persist` (1.7): `snapshot`, `save`, `load`, `LoadError`: a phone's state to and from its `Store` (group state rebuilt by replay)
- `seed` (1.9, ADR 0032): `seed(n)`, `unseed`, `current`, `random_bytes`, `fill_seeded`, `SEEDED_BUILD` (in a build with `--cfg getrandom_backend="custom"`, `scripts/sim-seeded.sh`, a test-only getrandom hook feeds vodozemac from the seed too, K19; the crate's one `unsafe` item), `Stream` (`fill`, `next_u64`, `below`, `chance`): after `seed(n)` this thread's random values (identity keys, recovery secrets, nonces, salts, pickle keys) come from a deterministic stream instead of the OS
- `runs` (1.9 and 1.10, ADR 0032): `world(seed, &RunConfig, &mut trace)` → `World` (the settled `Sim`, group, names, unfriended pairs, pairs who met, each key's owner, rounds; for debugging a seed), `all_pairs_met` (property: every phone's copy has only members who met in person; checked after every step and after healing), `keys_reach_only_readers` (property: no message sealed for a key its sender knew was out, and no phone, lost ones included, decrypts a message not sealed for it), `Unfriend`, `RunSummary::excused` (known issues a run met, by K-number: K16, K30, K34), `RunSummary::replay_rounds` and `most_replay_rounds` (the most rounds any phone's full replay needed; a run that reaches the rules' bound of 8 is excused as K7, ADR 0053), `readable` (keys shown as phone names), `run(seed, &RunConfig)` → `RunSummary` / `RunFailure` (its `Display` gives the seed, the replay command and every step): a random world from one seed, with faults, healed and synced until nothing changes, then checked (members agree; phones that think they're in are exactly the members; every pair met; no unfriended pair shares the group)
- `sync`: re-export of `firl_engine::sync` (`VersionVector`, `Planner`, `respond`)
- `sim`: `Sim` (incl. `seeded(seed, names)`: every random value in the run comes from one seed, `seed`, `world` (the simulator's own random choices, a separate stream); `faults: Faults` (`loss_percent`: sync requests or replies lost, `jitter_ms`: random extra answer time, `reboot_percent`: an app killed mid-sync restarts from its store; all drawn from `world`), `partition(parts)` / `heal()`: phones in different parts can't reach each other; `leave`, `vote`, `unfriend`, `revoke_approval`, `end_guardianship`, `post_held`, `ack`: after receiving a membership change an honest phone owes an acknowledgement; any message it posts carries it, and a `Seen` goes out only if none did within `ack_delay_secs` (`ACK_DELAY_SECS`, 60 s; K9); `tick(secs)`: time passes and due `Seen`s go out; `lose_phone` (the old phone goes to `lost`: a thief holds it and gets whatever is still sent to its key), `recovery_words`, `recover_from_words`, `revoke_lost_key` (the words revoke the old key without moving to a new one; contacts post it), `hold_key_change`; `sealed_log` (`SealAudit`: every chat message with the keys it was sealed for and the keys its sender knew were out, roadmap 1.10); held revocations follow moved keys (an unfriend of someone who recovered still applies); after a sync a member hands its copy of the group to a reachable member whose phone has none (a recovered phone whose move reached the group after its recovery; `firl-node` must do the same); every phone sets up a recovery key at start and writes the words on `paper`; `add_member` (a phone that was in the group before merges the adder's history into its own copy, so its numbers never go back, K33); `send` (`try_send` returns why it couldn't) syncs the group with reachable members first (K21, ADR 0028), then encrypts with `firl-engine` and delivers key shares as Olm `Direct`s, kept in `mail` while the receiver is unreachable; when a pairwise session appears, keys owed to that peer are re-shared (K22); `texts` shows what a phone can decrypt, `locked` what it can't; `set_identity`, `deliver_mail`; `attach_store` and `restart`: the phone saves after every change and reloads on restart; a phone answering a sync saves its moved Olm ratchet before the reply leaves), `RecoverError`, `setup_recovery`, `Phone` (`reboot_after_fetches`: the app is killed mid-sync after that many fetches, `held` revocations, `own_moves` (its old key's move, carried into new groups, K15), `ack_owed`, `crypto`, `device_keys`, `store`, `pickle_key`), `SyncReport` (incl. `turned_away`: messages left for later by the waiting limit, K4; `too_early`: messages dated too far ahead, K29; `out`: a refusal's proof showed this phone it's no longer a member, K5; `unsealed`: phones skipped for want of a pairwise session, ADR 0030; `lost`, `rebooted`, `peers_rebooted`: faults met on the way, 1.9); every sync reply is sealed to the asker over Olm, and `Sim::wire` keeps them as they crossed the network (K23); `Phone::clock_offset` and `Sim::clock(i)`: a phone whose clock is off writes and judges times by its own clock

## Commands / events
None (library API only).

## Ports
- **Uses:** `DeviceSigner` (through `Identity`; `SoftwareSigner` by default, any signer via `Identity::from_signer`).
- **Implements:** none.

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto` (P-256 verify), `firl-protocol` (versions, frames, signing bytes), `firl-rules` (group rules), `firl-engine` (encryption sessions), `firl-ports` `Store`/`MemoryStore`, `firl-ports` (feature `dev`, for `SoftwareSigner`). External: getrandom (OS randomness for keys, nonces and salts when the thread isn't seeded), rand (the version vodozemac uses; seeded runs reseed its per-thread generator), serde. Dev: `firl-store-sqlcipher`, `tempfile` (restart scenarios on real database files).
- **Used by:** nothing (reference only).

## Invariants & security guarantees
- The seeded getrandom hook exists only in a build with `--cfg getrandom_backend="custom"` (`scripts/sim-seeded.sh`); `scripts/check-deps.py` fails if a cargo config sets it or another crate holds the hook (ADR 0032).
- A group is valid only if every pair of members has a valid MetCert (`group_needs_every_pair_to_have_met`, `every_phone_rejects_a_cheating_add`).
- A supervised child's pairs also need a parent approval (`tests/parents.rs`).
- Messages with bad signatures, or a second different message with the same number, are rejected (`tampered_messages_are_rejected_and_fetched_elsewhere`, `same_number_different_content_is_caught`).
- Removed members are cut off (`removed_member_is_cut_off`, `removed_members_racing_messages_are_void`); removal needs a majority (`removal_needs_more_than_half_of_the_others`, `votes_expire_after_seven_days`).
- The unfriender leaves shared groups only (`unfriender_leaves_every_shared_group_and_only_those`); a revoked approval makes the child leave (`revoked_approval_makes_the_child_leave_groups_with_that_contact`), and approving again lets them back in (`approving_again_lets_the_child_back_in_with_that_contact`); revocations win over racing adds (`revocation_wins_over_a_racing_add`); racing adds end the same everywhere (`racing_adds_that_break_all_pairs_keep_exactly_one`).
- A message whose signature was swapped for its high-S twin is rejected (`high_s_copy_of_a_real_message_is_rejected`).
- If the device refuses to sign, nothing is applied or sent (`locked_key_sends_nothing`, `locked_key_cannot_meet`).
- Every record carries a signed protocol version; records of an unsupported version are refused, never applied (`message_from_a_newer_app_is_refused_not_misread`, `message_from_a_too_old_app_is_refused`, `a_met_cert_from_a_newer_app_does_not_count`).
- In the simulator, messages cross between phones as `firl-protocol` frames (`newer_peer_is_skipped_and_data_fetched_elsewhere`).

## Errors
`group::Reject` explains why a record was refused; `metcert::ExchangeError` why a meeting failed. Both have `SigningFailed(SignError)` for when the device won't sign. `Reject::UnsupportedVersion` and `Reject::Malformed` cover records from other protocol versions and bad bytes.

## Testing
- Integration scenarios: `tests/scenarios.rs` (16), `tests/parents.rs` (11; a child who recovered with the words gets the guardian link and approvals back and is still supervised in new groups, K72, ADR 0051), `tests/signing.rs` (4: P-256 identities, a locked key sends nothing / can't meet, high-S copies rejected), `tests/wire.rs` (7: every record round-trips as a frame; newer/older-version records refused; a newer peer is skipped in sync), `tests/rules.rs` (24: roadmap 1.4 rules, races and finality; approving again after a revoked approval; a backdated vote is void and a phone whose clock is behind still sends and votes (ADR 0027); a message dated a day ahead doesn't spread until its time (K29); a chat message soon after a change carries the acknowledgement, otherwise a `Seen` goes out after the delay (K9); a removed member and the loser of a racing add learn it from the refusal's proof (K5); each ending with every active phone agreeing), `tests/encryption.rs` (11: roadmap 1.6: members read each other; relays see only ciphertext; removed, departed and thief keys can't read new messages; newcomers read from joining; keys wait for offline members; recovery is a fresh start; tampering refused; a member who missed a removal catches up before sending, K21; sync replies hide membership from passing phones, K23), `tests/restart.rs` (6: roadmap 1.7: kill and restart keeps all state, in memory and in SQLCipher files; keys in the post survive; no store loses everything; another identity's data refused; a save replaces the previous one), `tests/random_runs.rs` (6: roadmaps 1.9 and 1.10: 16 random runs keep the group rules, spread over every CPU (`FIRL_SIM_RUNS` for more, `FIRL_SIM_FIRST` for the first seed; `scripts/property-runs.sh` runs 10,000 in the seeded build); the all-pairs check fails when a meeting is forgotten; the key check fails when a phone reads what wasn't sealed for it; `replay` with `FIRL_SIM_SEED`; a run does something; in the seeded build, a seed replays byte for byte: steps, wire bytes and final state), `tests/faults.rs` (9: roadmap 1.9: lost requests and replies are fetched elsewhere or later; a partition keeps halves apart until it heals; a phone rebooting mid-sync loses only what it hadn't saved; random reboots on both sides still converge; phones without a store never reboot; jitter changes who answers first; the same seed replays the same faults; a phone that reboots after answering keeps its session; a member added again keeps its own messages and numbers), `tests/seeded.rs` (3: roadmap 1.9: the same seed gives the same identities, recovery words, pickle keys, MetCerts, group ids and world choices; different seeds differ; unseeded worlds stay random), `tests/recovery.rs` (12: roadmap 1.5: lose a phone, recover from words, keep chatting in every group; thief cut off; wrong words; nobody reachable; a contact missed at recovery gets the key when they meet again, K22; new groups after recovery need no new meeting, and the carried move survives a restart, K15; roadmap 1.10: a lost phone revoked with the words gets no new keys; a recovered phone gets a group its move reached later; an unfriend follows the unfriended key when it moves).
- Run: `cargo nextest run -p firl-prototype` (or `cargo test -p firl-prototype`); seeded build: `scripts/sim-seeded.sh`.
- Demo: `cargo run -p firl-prototype --example demo`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/meeting.md`, `sync-catch-up.md`
- Flows: also `group-membership-change.md`
- ADRs: 0032 (seeded simulator runs), 0002 (P-256 keys), 0005 (unfriend), 0009 (guardian mode), 0010 (majority vote), 0022 (group rules), 0013 (module structure), 0018 (first-responder sync), 0019 (key/signature encoding), 0020 (wire format)
