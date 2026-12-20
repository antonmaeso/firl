# firl-mailbox

> The holder side of friend mailboxes: sealed text a friend keeps for someone else, within the limits set in Settings.

**Consensus-critical:** no (a holder keeps opaque blobs; nothing in a group depends on it)

## Purpose
ADR 0043 §8: when Alice can't reach Bob, a friend of both who agreed to hold
mail keeps Alice's sealed message until Bob picks it up. This crate holds the
rules a holder applies, so they can be tested without a phone, a network or a
clock. The phone stores the entries in its encrypted database later.

## Responsibilities
- Padding sizes (1, 4, 16, 64 KiB). The largest blob a holder keeps is 16 KiB by default and can be set to 1, 4 or 16 KiB in Settings; 64 KiB (photos, files) is never kept.
- Limits from Settings: total 1 to 50 MiB (default 5 MiB), one friend's share (default 1 MiB).
- Per-sender limit: one sender may use at most half of a friend's share.
- Refusals in a fixed order: not padded, too large, total full, friend full, sender full.
- Expiry after 14 days; mail is deleted only when the receiver acks it.
- `receipt_message`: the bytes the holder signs for a kept blob (label, time it is held until, the blob); the app signs with the identity key.
- A receipt (id and the time it expires) for each kept blob; the same blob left twice gets the first receipt and is kept once.
- `drop_slot`: deletes everything kept for a slot (when it stops being a friend or its key moves).
- `stored` and `restore`: save and reload the holder, with ids continuing after the largest.

**Not responsible for:**
- Signing receipts (`firl-node` signs `receipt_message` with the identity key) and checking them (the sender side, not built yet).
- Sealing, Olm, the wire format, the go-between path, or deciding who may deposit (`firl-node`, `firl-protocol`).
- Storage on disk (`firl-store-sqlcipher`, later).
- Clocks and timers: the caller passes the time in.

## Public API
- `padded_size(len)`: the smallest padding bucket that holds `len` bytes.
- `Limits::new(total, per_friend)`, `Limits::default()`, `with_max_blob(bytes)`: checked limits.
- `Holder<Slot, Sender>`: `new`, `restore`, `stored`, `deposit`, `fetch`, `ack`, `drop_slot`, `expire`, `set_limits`, `total_used`, `slot_used`, `len`, `is_empty`.
- `Receipt { deposit_id, held_until }`, `Refusal`, `LimitError`.

## Commands / events
None. Callers invoke `deposit`, `fetch`, `ack` and `expire` directly.

## Ports
- **Uses:** none.
- **Implements:** none.

## Depends on / used by
- **Depends on:** nothing outside the standard library.
- **Used by:** `firl-node` (the in-memory holder for `MailboxDeposit`, `MailboxFetch`, `MailboxAck`; roadmap 5.9).

## Invariants & security guarantees
- Only sizes that are exactly a padding bucket are kept; anything else is refused (`only_padded_sizes_are_kept`).
- Blobs above the largest blob set (16 KiB by default) are refused, and 64 KiB can't be set, so photos and files aren't held (`photo_sized_blobs_are_refused_text_is_kept`, `the_largest_blob_is_adjustable_in_settings`, `the_largest_blob_must_be_a_text_size`).
- A slot's total, a friend's share and the sender's half never go over their limits (`a_full_friend_share_refuses_new_mail_and_keeps_old`, `one_sender_can_use_at_most_half_a_friend_share`, `the_total_limit_applies_across_friends`).
- Full means refused, never dropped: old mail stays (`a_full_friend_share_refuses_new_mail_and_keeps_old`, `lowering_the_limit_refuses_new_mail_but_keeps_old`).
- The same blob left twice is kept once (`the_same_blob_left_twice_is_kept_once`); dropping a slot deletes only its mail (`dropping_a_slot_deletes_only_its_mail`); a saved holder restores its mail and ids (`a_saved_holder_restores_its_mail_and_ids`).
- Mail expires at 14 days and frees its space (`mail_expires_after_fourteen_days_and_frees_its_space`).
- Fetching doesn't delete; only an ack does, and only for the slot it was held for (`fetch_keeps_mail_until_it_is_acknowledged`, `an_ack_only_deletes_mail_held_for_that_slot`).
- The holder never sees content: it keeps bytes and compares sizes, slots and senders only.

## Errors
`Refusal` tells the sender to try the next holder; `LimitError` is shown
in Settings, which keeps the old value.

## Testing
- Unit tests: `core/crates/firl-mailbox/src/tests.rs` (20 tests).
- Run: `cd core && cargo test -p firl-mailbox`.

## Related flows & ADRs
- Flows: none yet (`flows/friend-mailbox.md` comes with roadmap 5.9).
- ADRs: `docs/adr/0043-friend-relays.md` (section 8 and Q5; accepted in chat on 2026-12-20, file status not yet updated).
