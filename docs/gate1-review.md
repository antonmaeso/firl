# Gate 1 review: decided rules, their code and their tests

**Status:** prepared 2026-12-14 for the Phase 1 review (`docs/ROADMAP.md` §4,
Gate 1); the user accepted every recommendation below on 2026-12-14, and the
fixes were made on 2026-12-15 (see "What was done after the review" at the
end; the tables above it are as reviewed, with the changed rows noted). It
reports what was found; ticking the Gate 1 boxes is the user's call. Test names below are real test functions (Rust `fn`, Kotlin `fun`),
checked by grepping the tree on this date.

## Gate 1 checklist status

| Gate 1 item | Found | Notes |
|---|---|---|
| All rules from `PLAN.md` §15 are implemented and have tests | **Not yet** | Of the 40 rules in the tables below (4 more are n/a): 33 implemented and tested, 2 implemented with tests missing, 2 implemented differently than decided (K70, K72), 3 deferred by the roadmap. Rules for guardians, recovery and votes run in `firl-rules` and the simulator but not yet in `firl-node` / the app (K71). |
| Property tests and fuzzers clean | **Property tests: clean; fuzzers: not reviewed here** | 1.10's properties (all-pairs, same state, no keys for removed/revoked keys) pass in the test suite (16 seeds) and, per `docs/testing.md`, in 10,000 seeds with only K16, K30 and K34 excused. Fuzz targets (1.11) are being built separately. |
| `docs/threat-model.md` first draft | **Done (draft)** | Every row now lists its tests or "none yet"; the gaps are listed below. |
| Coverage thresholds (CLAUDE.md: consensus ≥ 90%, others ≥ 80%) | **Not measured** | K11: `cargo llvm-cov` isn't run locally; check CI before Gate 1. |

Status words: **tested** = implemented and has tests; **missing tests** =
implemented, no test proves it; **differs** = implemented differently than
decided (a known issue, not fixed here); **deferred** = the roadmap puts it
later; **n/a** = a decision about process or tools, not a rule in code.

## Decided rules

### `PLAN.md` §15 (decisions 1–17; 18 is only proposed, ADR 0043)

| # | Rule | Where | Tests | Status |
|---|---|---|---|---|
| 15.1 | Kotlin + Compose, Android first (ADR 0001) | `app/` (ADR 0036) | `ModuleRulesTest` (Konsist), `scripts/build-android.sh` | n/a |
| 15.2 | Phones without a hardware keystore refuse to run; software keys in dev builds only (ADR 0002) | Not built: the app is a dev-only shell with software keys (ADR 0036). `SoftwareSigner` is behind the `dev` feature (`firl-ports`) | `software_signer_meets_the_contract`, `one_signers_signature_fails_under_another_key` (the port only) | **deferred** (Phase 3 onboarding; no release build exists yet to check that `dev` is off) |
| 15.3 | Attestation required in release builds, off in dev (ADR 0003) | Not built | none yet | **deferred** (roadmap 2.3, the meeting handshake) |
| 15.4 | vodozemac; group sessions rotate after 100 messages or 7 days and on every membership change (ADR 0004, 0024) | `firl-engine::sessions` (`ROTATE_AFTER_MESSAGES`, `ROTATE_AFTER_SECS`) | `sessions_rotate_after_100_messages_or_7_days`, `a_removed_member_cant_read_new_messages`, `a_removed_member_cant_decrypt_new_messages`, `someone_who_left_cant_decrypt_new_messages`, `nobody_gets_a_key_reshared_after_leaving_the_readers`, `a_thief_with_the_old_phone_cant_read_after_recovery` | tested |
| 15.5 | One device per person; a new phone is a key rotation (ADR 0006) | One P-256 identity key per person (`firl-types`, `firl-protocol`); `KeyRotation` in `firl-rules` | `the_recovery_key_moves_a_member_to_a_new_key`, `a_moved_key_cannot_be_added_back`, `lose_a_phone_recover_and_keep_chatting_in_every_group` | tested |
| 15.6a | Recovery with the QR / 24 words (ADR 0008, 0023) | `firl-crypto::recovery`; rotation in `firl-rules`; hand-over in `firl-prototype::sim` | `words_match_the_bip39_vectors`, `derived_key_never_changes`, `qr_round_trips_and_damage_is_caught`, `debug_never_shows_the_secret`, `wrong_words_recover_nothing`, `someone_elses_words_move_that_person_not_you`, `lose_a_phone_recover_and_keep_chatting_in_every_group` | tested (simulator; not in `firl-node`, K71) |
| 15.6b | Social recovery: 3 of 5 chosen friends, in person, 48 h wait the old key can cancel | `firl-protocol` (`MIN_RECOVERY_FRIENDS`, `SOCIAL_RECOVERY_DELAY_SECS`), `firl-rules` (`Authority::Friends`) | `rotation_with_too_few_friends_is_rejected`, `rotation_with_a_friend_counted_twice_is_rejected`, `friends_rotation_waits_48_hours`, `friends_need_to_wait_48_hours`, `the_old_key_can_cancel_during_the_wait`, `a_cancel_signed_before_the_move_does_not_count`, `cancel_only_counts_during_the_wait`, `friends_who_were_not_chosen_have_no_power` | **differs**: any 3 of however many (≥ 3) are chosen, no limit of 5 (K70). The in-person flow is Phase 5. *Since 2026-12-15: tested, a majority of the chosen, at least 3 (ADR 0050)* |
| 15.6c | One parent alone recovers a supervised child, at once | `firl-rules` (`Authority::Parent`, rank 2) | `a_parent_can_move_their_child_and_nobody_else_can`, `recovery_key_and_parent_rotations_are_immediate` | tested |
| 15.6d | Recovery brings back identity, contacts, all groups and guardian links | `firl-rules` carry-over; `firl-prototype::sim::recover_from_words` | `contacts_come_back_and_still_count_for_new_groups`, `new_groups_after_recovery_need_no_new_meeting`, `a_recovered_phone_gets_a_group_its_move_reached_later`, `meetings_with_the_old_key_count_for_the_new_one`, `a_child_who_recovered_with_the_words_is_still_supervised_k72` (ignored: fails) | **differs**: guardian links and approvals don't come back for new groups (K72). *Since 2026-12-15: tested, the K72 test passes (ADR 0051)* |
| 15.7 | No mailbox; stateless wake-up server; members relay for each other (ADR 0007) | Members relay: `firl-engine::sync`, `firl-node`. Wake-up server: not built | `messages_hop_between_phones_over_bluetooth_without_internet`, `tampered_messages_are_rejected_and_fetched_elsewhere`, `a_phone_that_was_offline_catches_up` | **deferred**: the wake-up server is roadmap 2.4 (members relaying is tested) |
| 15.8 | Removal by majority vote (more than half of the other members, votes live 7 days); anyone can leave (ADR 0010) | `firl-protocol` (`RemovalVote`, `VOTE_LIFETIME_SECS`), `firl-rules` | `removal_needs_more_than_half_of_the_others`, `concurrent_votes_count_once_synced`, `votes_expire_after_seven_days`, `removal_vote_expires_after_7_days`, `removal_vote_forged_is_rejected`, `voting_against_yourself_is_malformed`, `honest_votes_at_the_posting_time_still_remove`, `anyone_can_leave`, `leaving_a_group_reaches_the_others_and_can_be_undone` | tested (votes not in `firl-node`, K71) |
| 15.9 | Unfriend is one-sided; the unfriender leaves shared groups (ADR 0005, 0039) | `firl-protocol` (`ContactRevocation`), `firl-rules`, `firl-node::unfriend` | `unfriender_leaves_every_shared_group_and_only_those`, `unfriended_person_added_later_makes_the_unfriender_leave`, `unfriend_cancels_the_meeting_for_future_adds`, `unfriend_forged_by_someone_else_is_rejected`, `removing_a_contact_leaves_the_shared_groups_only`, `a_forged_unfriend_removes_nobody`, `removing_a_contact_reaches_the_other_phone` | tested (open: K1, K31, K34) |
| 15.10 | A revoked approval makes the child leave every group with that contact; no re-add unless the parent approves again (ADR 0009) | `firl-protocol` (`ApprovalRevocation`), `firl-rules` (`GuardianPolicy`) | `revoked_approval_makes_the_child_leave_groups_with_that_contact`, `revocation_after_the_add_makes_the_child_leave`, `approval_revocation_cancels_earlier_approvals_from_any_parent`, `approval_revocation_from_a_non_guardian_is_void`, `approving_again_lets_the_child_back_in_with_that_contact` (added in this review) | tested (not in `firl-node`, K71) |
| 15.11 | 13+; guardian mode is opt-in (ADR 0011) | Guardian mode: optional `GuardianCert` (`firl-rules`). Age: store listing and onboarding | `adults_are_not_affected`, `parent_and_child_can_chat_without_approval` | opt-in tested; age **n/a** (store, Phase 3) |
| 15.12 | Personal developer account first, organisation before launch (ADR 0012) | — | — | n/a |
| 15.13 | After recovery, old history isn't re-shared (fresh start) | `firl-engine::sessions` (keys only from the session's current index) | `a_recovered_phone_starts_fresh`, `a_newcomer_cant_read_what_was_sent_before_they_joined` | tested |
| 15.14 | Ports and adapters, sans-IO engine, policies as plug-ins, event-sourced log, commands in / events out (ADR 0013–0015) | All crates; `docs/architecture/allowed-deps.json` | `scripts/check-deps.py`, `ModuleRulesTest`, `same_messages_same_state_in_any_order`, `memory_store_meets_the_contract` | tested (exception: vodozemac's own randomness, K19) |
| 15.15 | Few crates first, split along the documented boundaries | `core/crates`, `allowed-deps.json` | `scripts/check-deps.py`, `scripts/gen-deps.py --check` | n/a (checked by script) |
| 15.16 | Koin for dependency injection (ADR 0016) | `app/app/build.gradle.kts` | — | n/a |
| 15.17 | Every module documented; tests at every level; enforced by CI and `CLAUDE.md` (ADR 0017) | `scripts/check-docs.py`, `check-flows.py`, CI | the scripts themselves | **missing tests**: coverage isn't measured (K11) |

### `PLAN.md` §4 (revocation and ordering) and §1 (core rules)

| # | Rule | Where | Tests | Status |
|---|---|---|---|---|
| 4.1 | A device key can be revoked by the recovery key, friends (48 h), a parent, or the device itself; its later messages are void and it gets no new keys | `firl-protocol` (`KeyRevocation`), `firl-rules` | `revocation_is_valid_for_every_authority`, `revocation_forged_by_a_stranger_is_rejected`, `friends_revocation_waits_48_hours_others_are_immediate`, `a_revoked_key_is_out_and_its_later_messages_void`, `a_lost_phone_revoked_with_the_words_gets_no_new_keys`, `a_thief_with_the_old_phone_is_cut_off` | tested |
| 4.2 | Guardianship ends by the parent or at an end date set at creation | `firl-protocol` (`GuardianshipEnd`, `GuardianCert::ends_at`), `firl-rules` | `guardianship_end_valid_and_round_trips`, `guardianship_end_forged_by_the_child_is_rejected`, `guardianship_end_ends_only_that_parents_earlier_link`, `guardian_link_expires_at_its_end_date`, `ended_guardianship_frees_the_child` | tested |
| 4.3 | Revocations sync first (ADR 0018, 0028) | `firl-engine::sync` (membership heads) | `membership_changes_are_fetched_before_chat`, `a_member_who_missed_a_removal_catches_up_before_sending` | tested |
| 4.4 | Revocations win over concurrent actions, unless the action was final (ADR 0022) | `firl-rules::group` | `revocation_wins_over_a_racing_add`, `an_unfriend_racing_an_unsettled_add_still_wins`, `an_unacknowledged_add_still_loses_to_a_concurrent_unfriend`, `a_stale_unfriend_cannot_undo_an_add_everyone_acknowledged`, `an_unfriend_cannot_undo_an_add_everyone_had_accepted` | tested (open: K1, K8, K31) |
| 4.5 | Racing adds that break all-pairs: the first in the deterministic order wins | `firl-rules::group` | `racing_adds_that_break_all_pairs_keep_exactly_one`, `racing_adds_of_people_who_met_succeed_on_a_second_try`, `the_loser_of_a_racing_add_learns_it` | tested (open: K12 wording, K6) |
| 1.1 | A group needs every pair of members to have met in person, checked by every phone | `firl-rules` (`MeetPolicy`) | `group_needs_every_pair_to_have_met`, `cannot_add_someone_who_has_not_met_everyone`, `every_phone_rejects_a_cheating_add`, `adding_someone_who_hasnt_met_everyone_is_void`, `a_group_needs_everyone_to_have_met`, `random_runs_keep_the_group_rules` | tested |
| 1.2 | A supervised child is grouped only with people a parent approved, checked by every phone | `firl-rules` (`GuardianPolicy`) | `child_cannot_group_with_an_unapproved_friend`, `a_hacked_app_cannot_sneak_an_unapproved_person_in`, `either_parent_can_approve`, `two_supervised_children_need_both_parents_approval`, `only_the_real_parent_can_approve` | tested, with the K72 gap |

### Accepted ADRs (rules not already above)

| ADR | Rule | Where | Tests | Status |
|---|---|---|---|---|
| 0019 | Compressed P-256 keys; ECDSA over SHA-256, raw low-S `r ‖ s`; high-S refused | `firl-crypto`, `firl-types` | `rfc6979_vector_verifies_in_low_s_form`, `rfc6979_vector_in_high_s_form_is_rejected`, `the_high_s_twin_of_a_valid_signature_is_rejected`, `compressed_and_uncompressed_parse_to_the_same_key`, `point_not_on_curve_is_rejected`, `high_s_copy_of_a_real_message_is_rejected` | tested |
| 0020 | Canonical postcard in versioned frames; newer versions refused before parsing; version signed | `firl-protocol::wire`, `version` | `frame_layout_is_pinned`, `newer_version_is_refused_before_reading_the_record`, `header_and_record_must_agree_on_version`, `trailing_bytes_are_refused`, `over_long_numbers_are_refused`, `unsorted_map_is_refused`, `accepted_bytes_are_canonical`, `signing_bytes_separate_domains_and_versions`, `newer_protocol_versions_are_refused`, `changing_the_version_of_a_signed_message_breaks_its_signature` | tested |
| 0021 | Records check themselves; rotations co-signed by the new key; authorities can't be the key itself; dated revocations cancel only earlier records | `firl-protocol::records` | `rotation_to_a_key_the_signer_does_not_hold_is_rejected`, `rotation_vouched_for_by_its_own_keys_is_rejected`, `rotation_signed_by_someone_else_is_rejected`, `unfriend_cancels_earlier_meetings_only`, `mutated_rotation_frames`, `mutated_vote_frames` | tested |
| 0022 | The log: admission (group, version, signature, no self-dep, equivocation refused, strangers kept out), one order, replay, `Seen` acknowledgements, cut-offs | `firl-rules::group` | `equivocation_is_refused_and_the_first_copy_kept`, `depending_on_yourself_is_refused`, `messages_wait_for_what_they_depend_on`, `strangers_messages_never_enter_the_log`, `a_create_by_someone_else_is_void`, `messages_before_create_in_the_order_are_void`, `records_posted_by_someone_else_are_void`, `needs_ack_until_a_message_has_seen_the_change`, `without_a_chat_message_a_seen_goes_out_after_the_delay`, `removed_members_racing_messages_are_void`, `same_messages_same_state_in_any_order` | tested; the 8-round bound on cut-off replay has no test of its own (K7) |
| 0023 | Recovery certs: first cert for a key wins; ranks (device < friends < recovery key / parent); the new key may post its own move; votes don't carry over | `firl-rules::group` | `the_first_recovery_cert_for_a_key_wins`, `recovery_cert_needs_both_signatures`, `a_recovery_key_that_isnt_registered_has_no_power`, `the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order`, `a_device_rotation_cannot_overrule_a_recovery`, `the_new_key_can_bring_its_own_move`, `a_stranger_cannot_bring_a_move_of_someone_not_in_the_group` | **missing tests** for two parts: votes don't carry over to the new key, and guardian links / approvals made with the old key count for the new one (only MetCerts are tested) |
| 0024 | Signed device keys; pre-keys checked and not replayable; a session key opens only its author's messages in that group | `firl-engine::sessions`, `firl-protocol` (`DeviceKeys`) | `forged_device_keys_are_refused`, `a_hello_from_keys_other_than_the_senders_is_refused`, `a_replayed_hello_doesnt_break_the_session`, `a_session_key_only_opens_its_own_authors_messages`, `damaged_ciphertext_doesnt_open`, `saved_sessions_reveal_no_keys_or_content` | tested (open: K20) |
| 0025 | Encrypted store (SQLCipher), key from the app | `firl-ports::store`, `firl-store-sqlcipher` | `sqlcipher_store_meets_the_contract`, `nothing_readable_on_disk`, `the_wrong_key_is_refused_and_destroys_nothing`, `debug_output_shows_no_key` | tested (hardware-wrapped key: K26, Phase 3) |
| 0026 | Incremental insert gives the same state as a full replay | `firl-rules::group` | `messages_that_saw_everything_never_replay_the_log`, `a_message_that_missed_one_replays_the_log_with_the_same_result`, `same_messages_same_state_in_any_order` | tested |
| 0027 | Message times never go back; votes judged at their message's time; future dates held back by the engine | `firl-rules`, `firl-engine::sync::admit` | `a_message_dated_before_what_it_had_seen_is_void`, `a_vote_dated_after_its_message_is_void`, `vote_liveness_is_judged_at_the_posting_time`, `a_phone_whose_clock_is_behind_still_sends`, `messages_dated_far_ahead_wait_for_their_time` | tested (open: K29) |
| 0029 | A refusal carries the proof | `firl-rules` (`exit_proof`), `firl-engine::sync::learn_exit` | `a_member_who_left_gets_the_proof`, `an_empty_or_unrelated_proof_doesnt_put_a_member_out`, `a_removed_member_learns_it_from_a_refusal` | tested |
| 0030 | Sync replies sealed to the asker over Olm | `firl-engine::sync` | `only_the_asker_opens_a_reply_from_the_phone_asked`, `no_session_no_reply`, `sync_replies_hide_membership_from_passing_phones` | tested (open: K30) |
| 0031 | Create/Add carry earlier key changes that prove themselves | `firl-rules::group` | `a_carried_move_must_prove_itself`, `a_move_by_the_old_key_itself_can_be_carried`, `the_old_key_cant_join_once_its_move_was_carried`, `an_add_can_carry_the_newcomers_move`, `a_new_group_counts_metcerts_made_before_a_recovery` | tested |
| 0032 | A simulator run replays from one seed | `firl-prototype::seed`, `scripts/sim-seeded.sh` | `the_same_seed_gives_the_same_world`, `the_same_seed_replays_the_same_faults`, `a_seed_replays_byte_for_byte_in_a_seeded_build` | tested |
| 0033 | Endpoint certs; only contacts answered; packets ≤ 1 MiB; proofs only about the members asked | `firl-protocol` (`EndpointCert`, `Packet`), `firl-net-iroh`, `firl-node` | `endpoint_cert_forged_or_swapped_is_rejected`, `a_stranger_gets_no_answer`, `a_contacts_cert_from_another_endpoint_gets_no_answer`, `a_packet_from_a_newer_app_is_refused_before_parsing`, `a_frame_over_the_limit_is_never_sent` and `proofs_are_only_about_the_people_asked_about` (both added in this review) | tested (proofs carry MetCerts only, K71) |
| 0034 | Hour-long test codes only in test builds; normal codes last 2 minutes | `firl-node` (`test-codes`), `scripts/check-test-codes.sh` | `a_normal_build_refuses_a_test_code`, `a_test_code_lasts_an_hour_and_no_longer`, `a_normal_code_still_expires_after_two_minutes`, `a_relabelled_code_is_refused_by_its_owner` | tested |
| 0037 | Meet by touch; nothing taken until the person confirms (step 1) | `app/feature-meet`, `app/platform-android` | `aTouchAsksFirst`, `anotherTouchCantSwapThePerson`, `nonsenseIsRefused` | step 1 tested; step 2 **deferred** (roadmap 2.3) |
| 0039, 0040, 0041 | Removing a contact on real phones; public test relay in dev builds only; catching up every 15 minutes | `firl-node`, `firl-ffi`, `app/` | `a_new_group_with_a_removed_person_is_left`, `a_code_from_before_the_removal_doesnt_undo_it`, `the_public_test_relay_is_one_secure_address`, `catching_up_needs_no_poke` | tested |

ADR 0035 and 0036 (the UniFFI object, the dev shell) are structure, tested by
`two_phones_meet_chat_and_restart` and `mistakes_are_errors_not_crashes`.
ADRs 0038, 0042 and 0043 are proposed, so not counted.

### Counts
44 rows; 4 are n/a (15.1, 15.12, 15.15, 15.16), leaving **40 rules**:
- **33 tested** (some with open known issues; ADR 0022's 8-round bound has
  no test of its own, K7; ADR 0037 step 2 is deferred);
- **2 missing tests**: ADR 0023 (two parts) and 15.17 (coverage, K11);
- **2 differ** from the decision: 15.6b (K70), 15.6d (K72);
- **3 deferred** by the roadmap: 15.2 (hardware keystore check), 15.3
  (attestation), 15.7 (the wake-up server).

## Gaps

Rules without a test, or threat-model rows with "none yet":
- ADR 0023: no test that votes don't carry over to the moved key, nor that a
  guardian link or approval made with the old key counts for the new one.
  These belong in `firl-rules` (consensus-critical), so they weren't added here.
- ADR 0022: the 8-round bound on cut-off replay (K7) isn't tested by itself.
- §15.2 / ADR 0019: nothing checks that a release build leaves out the `dev`
  feature (software keys); there is no release build yet (Phase 3).
- §15.17: coverage isn't measured locally (K11).
- Threat model, phone thief: hardware keys and biometrics, none yet (Phase 3, K26).
- Threat model, relay / wake-up server operator: content-free pushes, sealed
  tokens, a server that stores nothing: none yet (roadmap 2.4).
- Threat model, backup thief: the app's manifest turns backups off, but no test
  checks it.
- Threat model, friend relay owner and friend mailbox holder: none yet (ADR 0043
  is proposed; roadmap 2.9, 2.10).
- Threat model, stranger: attestation, none yet (roadmap 2.3).

Implemented differently than decided (known issues added, not fixed):
- **K70**: social recovery is any 3 of however many friends are chosen, not 3 of 5.
- **K72**: a child who recovered with the words isn't supervised in new groups
  (proven by the ignored test `a_child_who_recovered_with_the_words_is_still_supervised_k72`).
- **K71**: on real phones (`firl-node`, the app), guardians, approvals,
  recovery, key changes and votes aren't wired up yet; the rules and the
  simulator have them.

## Decisions the user must make at the Phase 1 review

The options come from `docs/known-issues.md` and the ADRs. **The
recommendations are this review's suggestions only; nothing is decided until
the user decides.**

| # | Question | Options | Recommendation (suggestion only) |
|---|---|---|---|
| K1 🔒 | A member colluding with a revoker (or a long-offline phone) can withhold `Seen` and keep an add unsettled, so a stale revocation can still void it | (a) keep "every other member acknowledged"; (b) final once a majority of the other members acknowledged; (c) final once most members acknowledged and some time has passed | **(c)**, decided together with K29: a majority alone lets a majority drop a revocation that really raced, while a time bound needs dates the rules can trust, which is K29. Until then, (a) is the safe default |
| K7 | Cut-off replay stops after 8 rounds | (a) prove a fixed point is always reached and drop the bound; (b) keep the bound, documented as part of the rules | **(b) now, (a) as follow-up**: the rule is deterministic either way and no run has needed 8 rounds; add a test that counts rounds in the 10,000 runs |
| K8 | Revocations posted by non-members still count against concurrent adds | (a) keep: an authentic record counts wherever it's posted; (b) only revocations in applied messages count | **(a)**: it only makes adds harder, never easier, and (b) lets whoever controls what gets applied decide whether a real revocation counts |
| K12 | PLAN.md §4 "lower hash wins" was made precise as "first in the deterministic order, hash breaks ties at the same causal depth" | (a) confirm the precise wording; (b) ask for the literal rule | **(a)**: same answer in the simple case, and the precise rule is what every phone runs and what the property test checks |
| K16 | The lost phone's last messages that the rotation's poster hadn't seen are void, which can void an unfriend or leave sent just before the loss | (a) keep (they may be a thief's); (b) keep revocations and leaves from the old key if dated before the rotation | **(a)** for now, revisit with K1/K29: (b) relies on dates, which a thief chooses |
| K29 🔒 | The rules accept any future date (only the engine holds them back) | (a) keep the engine's 5-minute hold; (b) a deterministic bound in the rules, e.g. relative to the causal past | **(b)**, as a separate ADR with a protocol change: it is what K1 and K16 need to be time-bounded safely. Also warn in the app when the clock is far off |
| K31 | A stale revocation can be void by its own effect, depending on entry ids | (a) leave as is (same membership either way); (b) never cut off the excused revocation itself | **(b)** if cheap, otherwise (a): same membership either way, but (b) makes the outcome easier to explain to people |
| K34 🔒 | An unfriend that never left a lost phone is lost with it | (a) accept: unfriend again from the new phone; (b) keep unfriends with the recovery key's backup; (c) post the unfriend to a contact as a sealed backup | **(c)** for Phase 5, (a) until then: (b) puts more on paper, and (c) fits the "friends hold sealed things" direction of ADR 0043 |
| K70 🔒 | Social recovery: 3 of how many? (new) | (a) exactly 5; (b) at most 5; (c) a threshold that grows with the list (e.g. a majority, at least 3) | **(c)** or (b): any 3 of a long list is weaker than PLAN.md meant |
| K72 🔒 | Supervision of new groups depends on someone carrying the child's guardian link (new) | (a) recovery hands back guardian links and approvals (from the parent's phone); (b) also make supervision known without the child's help (e.g. the parent's phone posts the link into the child's groups, or the parent is asked) | **(a) at once, (b) as an ADR**: (a) fixes the honest case; (b) covers a modified app on the child's phone, which PLAN.md §9 now leaves to OS parental controls |

Also before the gate (actions, not decisions): measure coverage (K11), and
check the fuzz targets (1.11) once they land.

## What was done after the review (2026-12-15)

The user accepted all the recommendations above on 2026-12-14. Branch
`gate1-fixes`, one commit per item; protocol version stays 1 in each ADR.

| # | Decision | Done | ADR | Tests |
|---|---|---|---|---|
| K29 | (b) a deterministic bound on future dates | **Stopped, not built.** A bound "relative to the causal past" can't tell a quiet group from a forged date: voiding would void honest chat after any quiet hour, and the workable form (a "trusted time" for time checks, anchored on other members' messages) makes friends' recovery and guardian end dates wait for another member's message in quiet groups (today's `friends_need_to_wait_48_hours` would fail). That cost wasn't in the review, so the user chooses among ADR 0048's options. The engine's 5-minute hold stays. The app's clock warning is K120 | 0048 (proposed) | none yet (listed in the ADR) |
| K31 | (b) never cut off the excused revocation itself | Done: a revocation whose effect ran at a final action is applied at its own turn; K31 closed | 0049 | `an_excused_revocation_is_never_void_by_its_own_effect_k31` (both orders), `a_stale_unfriend_cannot_undo_an_add_everyone_acknowledged` now requires it applied; the convergence property compares the new state too |
| K70 | (c) a threshold that grows with the list | Done: a majority of the chosen friends, at least 3 (3 of 5, 4 of 7), for friends-signed moves and revocations; PLAN.md §3.5/§15 updated; K70 closed | 0050 | `social_recovery_needs_a_majority_of_the_chosen_friends_k70` (3 of 7 and 3 of 6 refused, 4 of 7 accepted, …), `three_of_seven_friends_cant_revoke_a_key_but_four_can_k70`, threshold table and property test in `firl-protocol` |
| K72 | (a) now, (b) as an ADR | (a) done in the simulator: recovery hands back guardian links and approvals that name the old key. (b) proposed: MetCerts that mark a supervised child. K72 narrowed to (b); `firl-node` gets (a) with guardians (K71) | 0051 (part 1 accepted, part 2 proposed) | `a_child_who_recovered_with_the_words_is_still_supervised_k72` un-ignored and passing (also: an approved contact still works, the child's own new group carries the link) |
| K47 | (fix with ranges or a cap) | Done: the planner plans a bounded window per summary (2,000 per author, 20,000 in all) and the rest window by window in the same sync; the fuzz target's `PLAN_LIMIT` is gone; K47 closed | 0052 | `a_summary_claiming_two_to_the_sixty_messages_is_planned_quickly_k47`, `the_largest_number_is_planned_without_overflow_k47`, `an_honest_long_catch_up_comes_a_window_at_a_time_k47`, fuzz `a_huge_summary_is_planned_quickly` |
| K7 | (b) keep the bound as a rule, count rounds | Done, with a finding: counting showed the bound **is** reached. Racing removal votes whose cut-offs undo each other have no fixed point (seed 456 of 500 seeded runs; reproduced by a unit test), so (a), a proof, is impossible as the rules stand. Runs that reach it are reported as K7 (excused) rather than failing; K7 stays open for the user to decide whether such cycles need a rule of their own | 0053 | `racing_removals_that_undo_each_other_stop_at_the_round_bound_k7`, `a_history_with_a_cut_off_records_its_replay_rounds`, the convergence property (bound never exceeded), `RunSummary::replay_rounds` in every simulator run |
| K8 | (a) keep | Recorded in PLAN.md §4; K8 closed | — | existing |
| K12 | (a) confirm the precise wording | PLAN.md §4 now states the precise rule; K12 closed | — | existing |
| K1, K16, K34 | (c) with K29; (a) for now; (c) in Phase 5 | Left, as asked; known-issues rows record the decisions. K1 (c) and K16 wait for the user's K29 choice | — | — |

**Gate 1 items after these fixes** (not ticked; the user's call):
- *All §15 rules implemented and tested*: closer, still **not met**. The two
  "differs" rows (15.6b, 15.6d) are now tested. Left: ADR 0023's "votes don't
  carry over to the moved key" has no test (the K72 test now covers a
  guardian link and approval made with the old key counting for the new
  one, in a new group); 15.17 coverage isn't measured (K11); three rules are
  deferred by the roadmap; guardians and votes on real phones are K71.
- *Property tests and fuzzers clean*: property tests pass (the default 16
  seeds, and 500 seeded runs with K7 and K34 excused); the fuzz crate's tests
  pass. A new excused issue (K7, 1 in 500) is the user's to judge; a full
  10,000-seed run wasn't repeated here.
- *Threat model draft*: unchanged (done); the K72 row now names its test.
- *Coverage*: still not measured (K11).

