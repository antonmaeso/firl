# firl-node

> One phone's firl core: its state on a `Store`, driving the rules and the engine, talking to other phones through a `Transport`.

**Consensus-critical:** no (it calls the consensus-critical crates but decides nothing they decide; local orchestration only)

## Purpose
The fast track (ROADMAP §1a, milestone A) needs real phones, not simulated
ones. `firl-node` is what the simulator's `Phone` was, for one real device:
identity, contacts, groups, encryption sessions and an outbox, saved so an
app killed at any moment loses nothing, plus a driver that carries its
packets over the network (ADR 0033).

## Responsibilities
- `Node` (sans-IO): commands return the packets to send; answers to other
  phones come from `handle`. Contacts (MetCert, device keys, endpoint cert),
  groups (`firl_rules::Group`), `Sessions`, own message numbers, outbox.
- Saving: every change is written in one batch **before** what it produced
  leaves the phone: Olm state before a sealed reply (K32), own numbers kept
  and never lowered (K33), pairwise messages in a saved outbox (K28), only
  what changed (K25).
- Sync over the network: `begin_sync` / `SyncRun::next_request` /
  `on_sync_reply` / `finish_sync`, the first-responder planner from
  `firl-engine` (a bounded window at a time: `next_request` asks it for the
  next window once everyone was asked and every fetch answered, K47,
  ADR 0052), `admit` before insert (K4, K29), refusal proofs (K5).
- Removing a contact (`unfriend`, ADR 0039): signs and saves it, posts it into
  every group both are in (also later ones), tells those left behind, and drops
  whoever removed this phone's owner.
- Unsent messages (`unsent.rs`, ADR 0042): writing a message only saves it;
  the driver sends them in the order written, each group caught up with
  first, and each leaves the `unsent` table in the batch that posts it.
- `driver::Driver`: the async side over any `Transport`; implements
  `Inbound`. Never holds the node's lock across a network wait.
- `meeting` (all builds, roadmap 2.3, ADR 0045): meeting by NFC touch. Holds
  one meeting at a time (`touch_offer`, `touched`), runs the `firl-meet`
  handshake over the `Transport` (frames starting `firl-meet/1`, routed by the
  driver before packets), shows the emoji, and signs and keeps the MetCert
  only once **both** people confirmed. The phone with the smaller key sends
  its Olm `Hello` inside the confirmation, so the first message after meeting
  is never locked (K40).
- Wake-ups (`wake.rs`, roadmap 2.4, ADR 0046): this phone's push address and the server's key, sealed afresh for each contact; the sealed tokens contacts gave, dropped with the contact; the driver wakes a contact out of reach when it has news for them, at most once a minute.
- Recovery (`recovery.rs`, `directory.rs`; roadmap 2.5, ADR 0047): setting
  up a recovery key (the 24 words are returned once, never kept), restoring
  a new phone from the words (the secret in memory only), the moved card in
  the `Directory`, the hand-over of the old key to the recovered phone, the
  signed move, posting it into shared groups and starting the pairwise
  session with the new key (K30). Recovery certs travel in meeting codes and
  proofs; own and contacts' moves are carried into new groups (ADR 0031).
- Three Amigos recovery (`amigos.rs`, `vouch.rs`, `directory.rs`; ADR 0063,
  protocol v2): choosing at least 3 recovery friends (a new `RecoveryCert`,
  posted into groups as `KeyChange::RecoveryUpdate` and handed to every
  contact; a contact counts a changed list 48 hours after it arrives);
  friends vouching in person for a new phone (`LostCert`, `VouchAsk`,
  `Vouch`, `Vouched` packets; one new phone of a key per friend per 30
  days); the new phone assembling the rotation; vouched cards in the
  directory; contacts silent for 3 days looked up (at most 3 a round, each
  once a day, with a decoy slot) and followed once the move's 48 hours
  passed. `driver::dev_clock` (feature `dev` only) moves the clock on for
  tests; the rules never change.
- `meet` (feature `dev` only): meeting with pasted codes plus a `Meet`
  packet over the network (ADR 0033), for emulators and phone tests.

**Not responsible for:**
- The rules (`firl-rules`), encryption and sync logic (`firl-engine`),
  record formats (`firl-protocol`), the network itself (`firl-net-iroh`),
  hardware keys (the app's `DeviceSigner`).
- Not yet (fast track): guardians, social recovery, revoking a lost key without a new phone, approval revocations, votes; the simulator still covers those (`firl-prototype`, K10, K71).
- Carrying wake-up tokens between phones (needs a `firl-protocol` change, K100) and the HTTP `WakeSender` for phones (K101).
- Dev only (ADR 0066): `firl_node::dev_vouches` (re-exported from `firl-protocol`); `tests/dev_vouches.rs` (its own binary: the setting is process-wide); the in-memory world shared by the Three Amigos tests is `tests/amigos_world/`.

## Public API
- `Node`: `create(identity, store, pickle_key, now)`, `open(...)` (reload; `LoadError`), `new_pickle_key`, `set_endpoint`, `accept_cert`, `handle(from, packet, now, &mut to_sync)`, `create_group(name, members, proofs, now)`, `add_proofs_ask`, `add_member`, `send(group, text, now)` (`NodeError::Behind` when its own earlier messages must be fetched first, K33), `unfriend(other, now)`, `leave(group, now)`, `rename(contact, name)` and `name_of` (removed people too; a name chosen here never leaves the phone and wins over the one they sent), `set_profile(name, photo)` (the owner's, sent in the meeting card; in memory only, ADR 0065), `photo_of(who)` (the photo from their last meeting), `company(group)`, `tick(now)` (unposted unfriends, due `Seen`s, `ACK_DELAY_SECS`) and `tick_due(now)`, `revision()` (counts saved changes, K39), `begin_sync` / `on_sync_reply` / `finish_sync`, `begin_sync_from` (one contact only), `delivered`, queries `id`, `device_keys`, `endpoint`, `contacts`, `contact`, `contact_by_endpoint`, `groups`, `group`, `messages(group) -> Vec<ChatLine>` (causal order; each message decrypted once per start and kept in memory, `opened.rs`, K39), `clock_behind(now)` (K120: how far behind this phone's clock seems, from messages of two or more people held back as from the future), `summary(group)` (last line, unread count, and this phone's newest message not sent yet: K45) and `mark_read(group)`, `notes(group)` (who started it, came and left, and after how many messages), `reached(group)` (up to which of this phone's messages each member holds), `queue_send(group, text, now)`, `unsent(group)`, `groups_to_send`, `send_next(group, now)`, `discard_unsent(group, n)`, `Unsent`, `outbox_peers`, `outbox_for`, `proofs_for` (MetCerts with the members asked about, this phone's recovery cert and its moves); Three Amigos (ADR 0063): `recovery_friends`, the old phone's cancel (K153; `own_move_slots`, `on_own_move_found`, `pending_move`, `keep_move`, `cancel_move`, `own_cancel_values` (published by `Driver::cancel_move` next to the friends' cards), with `Driver::cancel_move`; the own slots are looked up once a day in `directory_round`, `own_move::OWN_MOVE_EVERY_SECS`), `choose_recovery_friends(friends, words, now)`, `recovery_cert_owed`, `learn_recovery(from, certs, now)`, `contact_recovery_at(id, now)`, `vouch_for(new, lost, now)`, `lost_key() -> LostKey`, `choose_vouchers`, `vouches_to_ask`, `on_vouch`, `vouched_cards(now)`, `vouch_lookups(now)`, `on_vouched_lookup`, `on_vouched_card`, `on_vouched_answer`; `Driver::choose_recovery_friends`, `vouch_for`, `choose_vouchers`, `ask_vouches`; `vouch::{VOUCH_LIMIT_SECS, SILENT_SECS, LOOKUPS_PER_ROUND, LOOKUP_EVERY_SECS}`; dev only `driver::dev_clock::{move_on, ahead}`; waiting chats (ADR 0064, `waiting_chat`): `wait_for_chat`, `waiting_chats`, `waiting_chat`, `made_from_waiting`, `cancel_waiting_chat`, `WaitingChat`, `WaitProblem`; wake-ups (ADR 0046): `set_push(PushAddress, ServerPublicKey)`, `clear_push`, `push`, `wake_token_for(contact)` (a fresh sealing), `accept_wake_token(from, token)`, `wake_token_of`, `forget_wake_token`. Re-exports `PushAddress`, `ServerPublicKey`.
- `SyncRun` (`next_request`, one at a time; `start` and `waiting`, side by side, answers to `Node::on_answer(run, ticket, answer, now)`, K38; `group`, `report`), `Asked`, `SyncReport`, `Outgoing`, `Contact`, `ChatLine`, `NodeError`, `Identity`.
- `meeting`: `Node::touch_offer(now, random)` (the touch to give, `None` while emoji are compared), `Node::touched(touch, now)` (their touch; the dialer's `Hello` frame), `Node::answer_meeting(from, frame, now)`, `Node::meeting(now) -> Option<MeetingView>` (id, who, name (theirs as sent unless named here), photo, emoji, `MeetingState`), `Node::confirm_meeting`, `Node::cancel_meeting`, `MeetStep`, re-exports `emoji`, `TOUCH_LIFETIME_SECS`, `CONFIRM_LIFETIME_SECS`, `MAX_PHOTO`, `MAX_PROFILE_NAME`. Driver: `touched`, `confirm_meeting` (sends, then delivers the outbox), `cancel_meeting`.
- `driver`: `Driver::new(node, transport, clock)`, `node()` (a `NodeGuard`: derefs to the `Node`; letting go of it after a saved change, or a change of the meeting on the screen, tells `changes()`), `changes()` → `Signal` (`notify`, `seen`, `after(seen)`; runtime-free; also told when a contact pokes or fetches, or a poke or sync is left to `retry`), `step_due()` and `retry_due()` (unix seconds when `step` / `retry` have work without news; `None`: nothing until a change; K39, ADR 0090), `net()`, `sync`, `sync_all`, `send`, `queue` (no network) and `send_queued` (unsent messages, in order; also run by `retry`), `create_group`, `create_chat` (`Created::Made` or, when the phones that hold needed proofs don't answer, `Created::Waiting(n)`, ADR 0064; tried again by `retry` and `catch_up`), `add_member`, `unfriend` and `leave` (no network; `retry` tells the others), `meet` (dev), `step` (background: poked syncs, outbox, acks), `retry` (background, in its own loop: pokes and syncs that did not get through), `deliver_outbox`, `flush`, `contacts`, `set_waker(Arc<dyn WakeSender>)` and `wake(contact)` (ADR 0046; `WAKE_GAP_SECS`); `set_directory`, `has_directory`, `recover(words)`, `directory_round(all)` (republish the moved card hourly, complete hand-overs, look up contacts out of reach at most every 6 h, or all with `all`), `REPUBLISH_SECS`, `LOOKUP_EVERY_SECS`; `Clock`, `system_clock`.
- Recovery (ADR 0047, ADR 0062): `set_up_recovery(now)` (the words, returned once; new words replace unused ones until the first meeting, then `NodeError::Recovery`), `recovery_cert`, `contact_recovery(id)`, `learn_recovery(from, certs)`, `can_recover()` (nobody knows this phone yet), `begin_recovery(words, now)` (a phone nobody knows; replaces a recovery cert set up here; again with the same words resumes after a restart), `recovering(now)`, `recovering_since()`, `recovery_needs_words(now)` (restarted before any contact answered), `check_recovery_words(text)` → `WordsCheck` (free function: count, unknown words, valid), `forget_recovery_secret`, `moved_card(now)`, `own_card`, `moves`, `waiting` and `on_card_lookup(who, values)` (the recovered side), `moved_slots`, `on_moved_lookup(old, values, now)` and `on_handover_answer(old, answer, now)` (the contact side). Hand-overs arrive through `handle` (`Packet::Proofs`).
- `directory`: `Card`, `Kind` (`Moved`, `Own`), `slot`, `seal`, `open`, `newest_move`, `newest_own`, `MOVED_CARD_SECS` (30 days), `FUTURE_SLACK_SECS`.
- `meet` (dev): `Node::meet_code`, `Node::whose_code` (who a code belongs to, to ask before taking it), `Node::scan`, `Node::meet_answer`, `MeetCode`, `QR_LIFETIME_SECS`, `short`. With the feature `test-codes` (ADR 0034, never in release builds): `Node::test_meet_code`, `TEST_CODE_LIFETIME_SECS`.
- `replica`: `create`, `compose`, `add_body`, `ComposeError` (ported from `firl-prototype`).
- `watch`: `Watcher::new`, `changes` -> `Event`s (new contacts, meetings with known ones, chats and messages since the last look).
- `directory::mainline(bootstrap)` (feature `host`, every build): the Mainline DHT directory, for the app too (`firl-ffi`). Re-exports `GroupId`, `PublicKey`, `IrohNetHandle`.
- `host` (feature `host`, ADR 0060): `open_phone(dir, HardwareKeys { signer, chain, storage_key }, relay, relay_only)` → the driver and the `KeyCheck` (a phone whose identity key is the app's hardware key; database, pickle and endpoint keys made from the storage key; builds without `dev` refuse a key whose own attestation fails and then ask the same app of everyone met); `check_own_key`; `HardwareSigner::new(sec1, sign_der)` (DER from the app → raw low-S, checked before use); re-exports `DeviceSigner`, `SignError`, `Level`, `Refusal`, `Verified`. With `dev` too: `open_dev_phone(dir, relay, bind, relay_only)`: a phone in a folder (software key and keys in a 0600 file), for `firl-cli` and `openDev`. Both: `dht_directory(bootstrap)` (the Mainline DHT directory); `HostError`. Re-exports `GroupId`, `PublicKey`, `IrohNetHandle`.
- Attestation (ADR 0060): `Identity::attested(signer, proof)` and `Identity::attestation` (the proof this phone's card carries); `Node::set_attestation(firl_meet::Attestation)` (how the other's card is checked; default: none needed in dev builds, every card refused otherwise).

## Commands / events
Commands are the `Node` / `Driver` methods above; results are return values
(events for the app arrive with the FFI, roadmap B.2).

## Ports
- **Uses:** `DeviceSigner` (through `Identity`), `Store`, `Transport`, `WakeSender` (optional), `Directory`; time passed in (`Clock`).
- **Implements:** `Inbound` (the `Driver`).

## Depends on / used by
- **Depends on:** `firl-types`, `firl-crypto`, `firl-protocol`, `firl-ports`, `firl-rules`, `firl-engine`, `firl-meet` (the handshake), `firl-wake` (sealing its push address, ADR 0046); external: `getrandom`, `serde`, `chacha20poly1305` 0.11 (sealing directory cards; already in the tree through vodozemac); with feature `host`, `firl-store-sqlcipher`, `firl-net-iroh`, `firl-attest` (the own key's attestation and the meeting check, ADR 0060) and `tokio`. Dev: `mainline` (a local DHT in `tests/iroh.rs`).
- **Used by:** `firl-cli` (fast track A.4); `firl-ffi` (the Kotlin app).

## Invariants & security guarantees
- Answers nothing to a stream whose cert isn't a valid cert of a contact naming the calling endpoint (`a_stranger_gets_no_answer`, `a_contacts_cert_from_another_endpoint_gets_no_answer`), over a byte pipe too (`a_stranger_on_the_pipe_gets_no_answer`).
- Works over any `Transport` unchanged, a Bluetooth-like byte pipe included (`two_phones_sync_a_group_over_the_pipe`, `a_phone_out_of_range_catches_up_over_the_pipe`).
- Only members are answered sync, sealed to the asker (`firl-engine`, ADR 0018/0030).
- Three Amigos (ADR 0063) 🔒, the old phone's cancel (K153): a move it didn't make is kept and cancelled in shared groups (`the_old_phone_cancels_a_move_it_did_not_make`); no cancel without a waiting move (`a_cancel_needs_a_move_that_is_still_waiting`); a forged move in its own slots isn't kept (`a_forged_move_in_the_old_phones_own_slots_is_not_kept`). A contact refuses a move that a published cancel covers (`a_contact_refuses_a_move_the_old_phone_cancelled`, with the snapshot before the cancel as the control). Too few vouchers, or anyone not chosen, can't vouch (`too_few_or_wrong_vouchers_are_refused`, `only_a_chosen_friend_can_vouch`); a friend vouches for one new phone of a key per 30 days (`a_friend_vouches_for_one_new_phone_a_month`); a phone in use won't take a lost key (`a_phone_in_use_wont_take_a_lost_key`); friends swapped by a thief count only after 48 hours, for contacts and groups (`friends_swapped_by_a_thief_dont_count`, `a_changed_list_counts_for_contacts_after_48_hours`, `friends_chosen_just_now_dont_move_an_older_group`); a rotation in the directory signed by others is ignored (`a_forged_rotation_in_the_directory_is_ignored`); contacts follow only after 48 hours (`three_friends_vouch_and_contacts_follow_after_48_hours`).
- Saves before sending: `a_responder_restarted_after_answering_can_still_answer_k32`, `undelivered_keys_survive_a_restart_k28`, `own_numbers_never_go_back_k33`, `a_restarted_phone_keeps_contacts_groups_and_sessions`.
- Never sends a message the rules would refuse (checked on a copy; `a_group_needs_everyone_to_have_met`).
- A message reaches a contact who was out of reach without anyone acting: failed pokes, and syncs whose poker couldn't be reached, are retried after 2 to 30 s, and a restarted phone pokes everyone once (`a_missed_poke_is_retried_k36`, `a_missed_poke_survives_a_restart_k36`, `a_sync_that_fails_after_a_poke_is_retried_k36`, `every_poker_is_asked`, `a_phone_that_stays_away_is_not_hammered`).
- Nothing is due on a quiet phone and reading wakes nobody; news makes `step` due at once and wakes whoever waits; a missed poke makes `retry` due later, and run only when due the message still arrives and the phones go quiet (K39; `a_quiet_phone_has_nothing_due_k39`, `news_wakes_the_phone_it_is_for_k39`, `a_missed_poke_comes_due_later_k39`). Whatever is left to `retry` wakes it, and idle rounds wake nobody (`a_sync_left_to_retry_wakes_it_k39`, `a_failed_poke_wakes_retry_k39`, `idle_rounds_wake_nobody_k39`). A chat is decrypted once, and reading saves nothing (`chat_texts_are_decrypted_once_k39`). Decrypted texts live in memory only, never in the store.
- Retrying a contact who is away doesn't delay the others (`step_never_waits_for_a_phone_being_retried`, `a_stuck_phone_doesnt_delay_retries_to_the_others`).
- A sync asks its members side by side, and `step` serves its pokers side by side: one who never answers holds up nobody else's messages (K38; `a_stuck_member_doesnt_hold_up_the_others_k38`, `a_stuck_poker_doesnt_hold_up_another_group_k38`).
- A contact can't keep the phone busy: at most 8 groups not shared with them are retried, for a day, and a contact gets about 30 s per round (`made_up_groups_cant_keep_a_phone_busy`, `a_slow_contact_cant_stretch_a_round`); real invitations still get through (`an_invitation_cut_short_is_retried`).
- A phone that left a group pokes nobody about it (`a_phone_that_left_a_group_pokes_nobody_about_it`).
- Asking whose code it is signs, sends and keeps nothing (`asking_whose_code_it_is_signs_and_starts_nothing`), and forged, expired or own codes are nobody's (`a_bad_code_is_nobodys`).
- 🔒 Each phone checks the other's card with the attestation check it was given, and its own card carries its identity's proof (`a_meeting_asks_for_the_attestation_each_phone_was_given`). A build without `dev` refuses to open with a key whose attestation fails (`a_release_build_refuses_a_key_without_attestation`) and refuses every card until told how to check (`a_release_build_requires_attestation`). The app's DER signatures are normalised and checked before use (`a_hardware_signer_takes_der_and_checks_it`); one storage key opens the same phone again, another doesn't (`a_dev_build_opens_a_phone_with_a_key_without_attestation`, `the_storage_key_makes_three_different_keys`).
- A key that needs the owner to unlock fails fast: a meeting's Confirm says to unlock and works after, and a message written meanwhile waits and is sent after the unlock (`a_locked_key_delays_signing_and_loses_nothing`).
- 🔒 Meeting by touch keeps nothing until both people confirmed the same emoji; "Not them" on either phone ends it on both (`two_phones_meet_by_touch_and_chat`, `not_them_ends_the_meeting_on_both_phones`, also when the first try meets a dead connection: `not_them_is_sent_again_after_a_dead_connection`). A touch expires after 60 s and an unconfirmed meeting after 5 min (`an_expired_touch_starts_nothing`, `a_meeting_not_confirmed_in_time_expires`). A `Hello` without this phone's touch is refused, and nobody else can step in while emoji are compared (`a_hello_without_the_touch_is_refused`, `nobody_else_can_step_in_while_emoji_are_compared`). MITM, ground keys, replayed touches, wrong identities and tampered transcripts are refused in `firl-meet`.
- The first message after meeting by touch is never locked, whoever writes first and whoever confirmed first (K40; `a_message_right_after_meeting_by_touch_is_never_locked`); meeting again and restarts work (`meeting_again_by_touch`, `a_contact_met_by_touch_survives_a_restart`, `the_watcher_reports_meetings_by_touch`).
- Meeting codes expire (`a_stale_meeting_code_is_refused`). Hour-long test codes don't compile in a release build (`scripts/check-test-codes.sh`), are refused by other builds (`a_normal_build_refuses_a_test_code`) and don't stretch normal codes (`a_relabelled_code_is_refused_by_its_owner`).

- Removing a contact leaves the shared groups and no others, works offline and survives a restart (`removing_a_contact_leaves_the_shared_groups_only`, `someone_out_of_reach_hears_later_also_after_a_restart`, `someone_who_missed_it_hears_when_they_write`, `a_new_group_with_a_removed_person_is_left`).
- Leaving a group works offline and survives a restart, changes no friendship, and can be undone by a member (`leaving_a_group_reaches_the_others_and_can_be_undone`). Leaving again is told at once too (`leaving_again_is_told_at_once`).
- 🔒 A name given to a contact stays on this phone, through restarts and meeting again (`a_name_given_to_a_contact_stays_on_this_phone`), and holds no invisible characters (`names_are_one_visible_line`).
- Unread counts survive a restart, skip one's own and locked messages, and are told to nobody (`unread_messages_are_counted_until_read`, `locked_messages_are_not_unread`); the summary shows a message not sent yet until it goes (`the_summary_shows_a_message_not_sent_yet_k45`).
- A message is delivered to someone only once their phone said it has it (`a_message_is_delivered_once_their_phone_has_it`); asking ends by itself (`checking_deliveries_comes_to_an_end`). 🔒 A false claim counts only for messages that exist (`a_false_claim_counts_only_for_what_exists`).
- A written message is sent once, in order, also after a restart, and a phone that is behind (K33) keeps it for later (`a_queued_message_is_sent_in_the_background`, `an_unsent_message_survives_a_restart`, `queued_messages_are_sent_in_order_and_once`, `one_that_cant_go_yet_is_kept_for_later`). A full disk doesn't send it twice (`a_full_disk_doesnt_send_it_twice`). One the rules refuse is kept, marked, and never retried (`a_chat_this_phone_left_refuses_at_once`, `one_the_rules_refuse_later_stays_marked_until_discarded`).
- Wake-ups (ADR 0046): a contact out of reach is woken when there is news for them, then fetches it (`a_phone_out_of_reach_is_woken_and_fetches_the_message`); one in reach isn't (`a_phone_in_reach_is_not_woken`); at most once a minute and only with their token (`a_phone_is_woken_at_most_once_a_minute_and_only_with_a_token`); queued messages wake too, retries and restarts never (`queued_messages_wake_too_but_retries_and_restarts_dont`); a gone address drops the token (`a_gone_address_drops_the_token`); settings and tokens survive a restart (`push_settings_and_contacts_tokens_survive_a_restart`). 🔒 Each contact gets its own sealing, can't read it, and only contacts' well-formed tokens are kept (`tokens_are_sealed_per_contact_and_only_contacts_tokens_are_kept`); a removed contact is never woken (`a_removed_contact_is_never_woken`).
- `catch_up` sends what waits first (K134, `catching_up_sends_what_waits_k134`) and finds news nobody told this phone about (`catching_up_needs_no_poke`); a delivery check asks only who fetched, not who is away (`a_delivery_check_asks_only_who_fetched`).
- A chat whose members' phones don't answer waits, survives a restart, and is made once one answers, by the retries or the background catch-up (ADR 0064; `a_chat_with_closed_phones_waits_and_is_made_when_one_opens`, `a_waiting_chat_survives_a_restart`, `the_background_catch_up_tries_waiting_chats`, `a_waiting_chat_can_be_cancelled`, `a_chat_with_everyone_in_reach_is_made_at_once`). 🔒 Each try is a full `create_group`: two who never met are refused once a phone answers, and the reason is kept (`a_waiting_chat_of_people_who_never_met_is_refused_once_one_answers`).
- A message over `MAX_MESSAGE_CHARS` (1,500) or `MAX_MESSAGE_WORDS` (150) is refused before anything is kept, and the longest allowed one travels (`a_message_longer_than_the_limit_is_refused_k63`, `a_message_with_more_than_150_words_is_refused`); one queued before the limit got shorter still goes out (`a_queued_message_over_a_newer_limit_still_goes_out`); a chat's name is cleaned like a contact's: one visible line of at most `MAX_NAME_CHARS` (`a_chat_name_is_kept_short_and_on_one_line_k63`).
- A clock far behind is noticed once two people's messages are held back, not for one person's clock alone, and not once it is right (`a_clock_far_behind_is_noticed_k120`).
- Someone out of reach is reported as that (`NodeError::OutOfReach`), never as a stranger (`a_phone_out_of_reach_isnt_a_stranger`).
- Notes end with the same people as the group, also where an unfriending raced an add (`notes_agree_with_who_is_in_the_group`).
- 🔒 Notes are the same on every phone and never say that someone left because of an unfriending (`notes_say_who_came_and_went`).
- 🔒 Proofs hold only MetCerts with the people asked about (`proofs_are_only_about_the_people_asked_about`), plus this phone's own recovery cert and moves.
- Recovery (ADR 0047): a phone restored from the words is found by its contacts and chats again in its groups, reading only new messages (`a_friend_met_by_touch_finds_the_recovered_phone`, `meeting_again_by_touch_hands_over_later_words`, `a_recovery_cert_that_did_not_arrive_comes_due_k39`, `a_recovered_contact_is_not_stuck_with_the_old_keys_name`, `a_phone_restored_from_the_words_is_found_and_chats_again`; over iroh and a local DHT: `a_recovered_phone_is_found_through_the_dht_and_chats_again`); hand-overs and moves survive restarts, and typing the words again resumes (`hand_overs_and_moves_survive_restarts`, `the_recovery_secret_is_never_saved`).
- 🔒 The recovery secret and words are never saved (`the_recovery_secret_is_never_saved`). 🔒 A card not signed by the contact's registered recovery key, a replayed or stale card, an already followed move and a forged move in the answer change nothing (`a_forged_moved_card_is_refused`, `stale_and_replayed_cards_are_refused`, `a_followed_move_is_not_followed_again`, `a_forged_move_in_the_answer_is_refused`); nothing published means nothing found (`nobody_moved_means_nothing_found`). 🔒 Only someone who met the old key gets the move, and only a recovering phone answers a stranger at all, with nothing but that (`a_handover_needs_a_meeting_with_the_old_key`). Cards are sealed: another key or slot reads nothing, and the slot shows no key (`a_card_opens_only_with_the_key_it_was_sealed_for`).
- 🔒 A removed person gets no MetCerts and can't invite this phone (`a_removed_person_cant_start_a_chat_or_ask_for_proofs`). Only their signer's unfriend counts (`a_forged_unfriend_removes_nobody`), codes from before it don't undo it (`a_code_from_before_the_removal_doesnt_undo_it`), and it doesn't count against a later meeting (`meeting_again_makes_them_contacts_again`).

## Errors
`NodeError`: `Store` (nothing was sent; retry), `Compose` (the rules refuse it or the key didn't sign), `UnknownGroup`, `NotAContact`, `Meet` (show why; meeting by touch too), `Behind` (sync, then try again), `BadToken` (not a push address or wake-up token), `Recovery` (show why: bad words, not an empty phone, already set up, a move that doesn't check out), `TooLong` (a message over `MAX_MESSAGE_CHARS`, 10,000; nothing kept, K63). `LoadError` on reload: `Store`, `Damaged`, `Empty`.

## Testing
- `tests/node.rs` (feature `dev`): phones over an in-memory transport: meeting, groups, chat, offline catch-up, restarts, K28/K32/K33, retries after a lost connection, a group made right after meeting, strangers and replayed certs; waking a phone out of reach through a fake wake-up server that opens tokens like the real one.
- `src/node.rs` (feature `dev`), `src/driver.rs`: who gets poked, retry waits. `src/unsent.rs`: the queue of unsent messages.
- `tests/iroh.rs` (feature `dev`): two phones meet (by code and by touch) and chat over real iroh connections on localhost.
- `src/meeting.rs`: a release build requires a key attestation, a dev build goes without. `src/host.rs` (feature `host`): opening with a hardware key and a storage key; run `cargo test -p firl-node --features host --lib` for the release-build test (no `dev`).
- Fuzzing (roadmap 1.11): `core/fuzz` targets `meet_code` (pasted codes, `whose_code`), `meeting` (touches and meeting frames, ADR 0045), `node_packet` (any packet to `handle`, `accept_cert` and `on_sync_reply` of a phone in a group) and `store_load` (a damaged store to `Node::open`); `docs/testing.md`, "Fuzzing".
- `tests/pipe.rs` (feature `dev`, roadmap 2.2, ADR 0044): phones meet, sync a group, catch up after being out of range, and refuse a stranger, over in-memory byte pipes with a 20-byte MTU, and meet by touch over the pipe (`firl_ports::MemoryPipeNet`).
- `tests/recovery.rs` (feature `dev`, roadmap 2.5): recovery with the words and discovery through a `MemoryDirectory`: found and chatting again, restarts, forged/replayed/stale cards, hand-overs from strangers, forged answers, unknown keys, recovery certs at meetings and in proofs; roadmap 3.2: a fresh phone with its own words can still recover, words are needed again after a restart until someone answered, new words replace unused ones until the first meeting, typed words are checked word by word. `src/directory.rs`: card sealing and choosing.
- `tests/amigos.rs` (feature `dev`, ADR 0063): Three Amigos recovery with in-memory phones and directory, days passed by moving the clock; `tests/node.rs`: choosing recovery friends; `tests/iroh.rs` (features `dev,host`): six phones over real connections and a local Mainline DHT (`three_amigos_over_real_connections_and_the_dht`). All in one command: `scripts/three-amigos.sh`.
- Run: `cd core && cargo nextest run -p firl-node --features dev` (or `cargo test`).

## Related flows & ADRs
- Flows: `docs/architecture/flows/sync-catch-up.md`, `group-membership-change.md`, `send-message.md`, `meeting.md`, `app-restart.md`, `recovery-qr.md`, `recovery-social.md`, `onboarding.md`.
- ADRs: 0005, 0018, 0023, 0024, 0028, 0030, 0031, 0033, 0037, 0039, 0041, 0044, 0045, 0046, 0047, 0060, 0062, 0063, 0064.
