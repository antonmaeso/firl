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
| Stranger | join a chat | in-person meeting bound to QR + Noise, attestation | |
| Member with a hacked app | add someone who hasn't met everyone | every phone checks every policy | `every_phone_rejects_a_cheating_add` |
| Child bypassing a parent | add unapproved contacts | every phone checks approvals; OS parental controls | `a_hacked_app_cannot_sneak_an_unapproved_person_in` |
| Relaying phone | alter messages, re-encode a signature (high-S twin) or a record (non-canonical bytes), or relabel its version | author signatures; low-S only (ADR 0019); canonical frames with a signed version (ADR 0020) | `tampered_messages_are_rejected_and_fetched_elsewhere`, `high_s_copy_of_a_real_message_is_rejected`, `changing_the_version_of_a_signed_message_breaks_its_signature`, `over_long_numbers_are_refused` |
| Colluding recovery friends | take over someone's identity | ≥ 3 distinct friends; 48 h delay before it takes effect; the old key can cancel (1.5) | `rotation_with_a_friend_counted_twice_is_rejected`, `friends_rotation_waits_48_hours` |
| Stranger / modified client | forge an unfriend, vote, approval revocation or key revocation in someone else's name; move a victim onto the attacker's key | every record signed by the person it speaks for; rotations co-signed by the new key | `unfriend_forged_by_someone_else_is_rejected`, `removal_vote_forged_is_rejected`, `revocation_forged_by_a_stranger_is_rejected`, `rotation_to_a_key_the_signer_does_not_hold_is_rejected` |
| Backup thief | read history | no cloud backups, device-only keys | |

## Out of scope
Rooted/jailbroken phones, OS-level malware, a user forced to unlock their phone.
