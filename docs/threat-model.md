# Threat model

**Status:** first draft (from `docs/PLAN.md` section 1). Expanded in Phase 1 and before the audit.

## Assets
Identity keys · message content · who-talks-to-whom · group membership · guardian approvals · recovery secrets.

## Attackers and defences
| Attacker | Goal | Defences | Tests (to be linked) |
|---|---|---|---|
| Phone thief | read messages, impersonate | hardware keys + biometrics, encrypted DB, remote revocation | |
| Network snooper | read/alter traffic | E2E encryption, authenticated QUIC | |
| Relay / wake-server operator | read content, map relationships | E2E encryption, content-free pushes, sealed tokens, server stores nothing | |
| Stranger | join a chat | in-person meeting: a touch bound to the Noise handshake (ADR 0037; dev build: the touch swaps codes), both people confirm; attestation. Proposed (ADR 0038): Bluetooth LE or one-way QR where touch can't work, with a key commitment so the emoji can't be ground | `aTouchAsksFirst`, `anotherTouchCantSwapThePerson`, `nonsenseIsRefused`, `a_bad_code_is_nobodys` |
| Member with a hacked app | add someone who hasn't met everyone | every phone checks every policy | `every_phone_rejects_a_cheating_add` |
| Child bypassing a parent | add unapproved contacts | every phone checks approvals; OS parental controls | `a_hacked_app_cannot_sneak_an_unapproved_person_in` |
| Relaying phone | alter messages, re-encode a signature (high-S twin) or a record (non-canonical bytes), or relabel its version | author signatures; low-S only (ADR 0019); canonical frames with a signed version (ADR 0020) | `tampered_messages_are_rejected_and_fetched_elsewhere`, `high_s_copy_of_a_real_message_is_rejected`, `changing_the_version_of_a_signed_message_breaks_its_signature`, `over_long_numbers_are_refused` |
| Colluding recovery friends | take over someone's identity | ≥ 3 distinct friends; 48 h delay before it takes effect; the old key can cancel (1.5) | `rotation_with_a_friend_counted_twice_is_rejected`, `friends_rotation_waits_48_hours` |
| Stranger / modified client | forge an unfriend, vote, approval revocation or key revocation in someone else's name; move a victim onto the attacker's key | every record signed by the person it speaks for; rotations co-signed by the new key | `unfriend_forged_by_someone_else_is_rejected`, `removal_vote_forged_is_rejected`, `revocation_forged_by_a_stranger_is_rejected`, `rotation_to_a_key_the_signer_does_not_hold_is_rejected` |
| Member with a hacked app | keep writing after being removed; send two versions of a message; fake a parent's revocation; win a race by sending things in a clever order | cut-off by causal clock; equivocation refused; parent records only count from a guardian of the child; one deterministic order and replay (ADR 0022) | `removed_members_racing_messages_are_void`, `anyone_can_leave`, `equivocation_is_refused_and_the_first_copy_kept`, `approval_revocation_from_a_non_guardian_is_void`, `same_messages_same_state_in_any_order` |
| Child's contact racing a parent | get added while the parent revokes | revocations win over concurrent adds | `revocation_wins_over_a_racing_add` |
| Member with stale `deps` | claim not to have seen an old add, so an unfriend voids it and the newcomer's history | an add is final once every other member acknowledged it before the revocation; then the revocation only makes its author leave (ADR 0022) | `a_stale_unfriend_cannot_undo_an_add_everyone_acknowledged`, `an_unfriend_cannot_undo_an_add_everyone_had_accepted` |
| Phone thief (key changes) | keep the stolen identity: move the key to their own phone, register their own recovery key, or block social recovery | the recovery key / parent outrank a device move, in either order; the first recovery cert in a group wins; recovery certs need the recovery key's signature; cancels only count during the wait (ADR 0023) | `the_recovery_key_beats_a_thief_with_the_old_phone_in_either_order`, `the_first_recovery_cert_for_a_key_wins`, `recovery_cert_needs_both_signatures`, `a_cancel_signed_before_the_move_does_not_count`, `a_thief_with_the_old_phone_is_cut_off` |
| Stranger / modified client (recovery) | move someone's key with a fake recovery key or unchosen "friends" | the authority must be registered for that key in the group | `a_recovery_key_that_isnt_registered_has_no_power`, `friends_who_were_not_chosen_have_no_power`, `a_parent_can_move_their_child_and_nobody_else_can` |
| Someone who finds the recovery words | take over the identity | none by design: the words are as powerful as the phone (PLAN.md §3.5); keep them safe | `someone_elses_words_move_that_person_not_you` |
| Removed member / someone who left | keep reading the group | rotation on any change of readers; keys go only to current readers (ADR 0024) | `a_removed_member_cant_decrypt_new_messages`, `someone_who_left_cant_decrypt_new_messages`, `a_removed_member_cant_read_new_messages` |
| Relaying phone / network | read messages passing through | `Body::Chat` holds only Megolm ciphertext; key shares are Olm-encrypted per receiver | `relaying_phones_see_only_ciphertext`, `passing_phones_see_no_content_or_keys` |
| Thief with a moved key | read after the owner recovered | the move changes the readers, so every member rotates; the old key gets no new sessions | `a_thief_with_the_old_phone_cant_read_after_recovery` |
| Impostor (encryption keys) | get keys meant for someone by publishing their own Olm keys under that identity, or replaying a Hello | device keys signed by the identity key; pre-key messages checked against them; replays refused | `forged_device_keys_are_refused`, `a_hello_from_keys_other_than_the_senders_is_refused`, `a_replayed_hello_doesnt_break_the_session`, `a_session_key_only_opens_its_own_authors_messages` |
| Phone thief (database file) | read the database copied off the phone | SQLCipher with a random key from the app (hardware-wrapped in Phase 3); sessions also encrypted as pickles; a wrong key is refused (ADR 0025) | `nothing_readable_on_disk`, `the_wrong_key_is_refused_and_destroys_nothing`, `saved_sessions_reveal_no_keys_or_content` |
| Someone with an old meeting code | meet without being there | codes last 2 minutes; hour-long test codes can't be in a release build and other builds refuse them (ADR 0034) | `a_stale_meeting_code_is_refused`, `a_normal_build_refuses_a_test_code`, `scripts/check-test-codes.sh` |
| Friend relay owner (ADR 0043, proposed) | read messages or learn who talks to whom | QUIC end to end and Olm/Megolm, so no content; only people the owner accepted pass through; used only when direct fails. **Not defended:** it sees who, when, how much and IP addresses of traffic it carries, and knows those people. Stated on the ask and accept screens | |
| Friend mailbox holder (ADR 0043, proposed) | read held mail; learn who writes to whom; drop mail; fill a friend's storage | sealed to the receiver's mailbox key and padded, so no content or kind; signed receipts plus a second holder; per-friend, per-sender and total limits; refused when full, never silently dropped. **Not defended:** the holder's device sees that A left something for B, its size bucket, and when B picked it up; a modified app could record it | |
| Backup thief | read history | no cloud backups, device-only keys | |

## Out of scope
Rooted/jailbroken phones, OS-level malware, a user forced to unlock their phone.
