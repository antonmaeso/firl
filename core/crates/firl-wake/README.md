# firl-wake

> Sealed wake-up tokens: a phone's push address sealed to the wake-up server's public key, so the contacts who carry it can't read it.

**Consensus-critical:** no (only a phone and the wake-up server read a token; nothing in a group depends on it)

## Purpose
A sleeping phone can only be woken through a push service, and the
wake-up server must not keep anyone's push address (ADR 0007). So the phone
seals its address to the server's key and hands the sealed token to its
contacts; one of them gives it to the server when the phone can't be
reached, and the server opens it in memory (ADR 0046). This crate is the
token format, shared by `firl-node` (sealing, checking) and
`firl-wake-server` (opening).

## Responsibilities
- `seal`: HPKE (RFC 9180, base mode, X25519 + HKDF-SHA256 +
  ChaCha20-Poly1305) of the padded address; a fresh encapsulation each time.
- `open`: with the current key or one being retired (key id in the header);
  refuses anything changed, made up, or with odd contents.
- `check_shape`: what a phone checks before keeping a contact's token.
- The server's key pair, as 64 hex digits.

**Not responsible for:**
- Sending pushes, the rate limit, HTTP (`firl-wake-server`).
- When to wake whom, and keeping tokens (`firl-node`).
- Carrying tokens between phones (ADR 0046 decision 2, K100).

## Public API
- `PushAddress` (`UnifiedPush(url)`, `Fcm(token)`; `check`; `Debug` shows only the kind).
- `ServerSecretKey` (`generate`, `from_bytes`, `from_hex`, `to_hex`, `public`; `Debug` hides it), `ServerPublicKey` (`from_bytes`, `from_hex`, `to_bytes`, `to_hex`, `id`).
- `seal(&PushAddress, ServerPublicKey) -> Result<Vec<u8>, TokenError>`, `open(token, &[ServerSecretKey]) -> Result<PushAddress, TokenError>`, `check_shape(token)`.
- `TokenError` (`Malformed`, `UnknownKey`, `Forged`, `BadAddress`); constants `TOKEN_LEN` (567), `PLAIN_LEN` (512), `MAX_ADDRESS`, `MAGIC`, `VERSION`.
- Format: `docs/protocol/wire-format.md` ("Wake-up tokens").

## Commands / events
None.

## Ports
- **Uses:** none (the OS random source, through `hpke`, for fresh keys).
- **Implements:** none.

## Depends on / used by
- **Depends on:** no firl crate. External: `hpke` 0.14 (MIT OR Apache-2.0; features `alloc`, `x25519`, `chacha`, `getrandom`; already in the tree through vodozemac).
- **Used by:** `firl-node`, `firl-wake-server`.

## Invariants & security guarantees
- 🔒 Only the server's key opens a token; a contact can't read the address (`another_key_cant_open_it`, `the_address_doesnt_show_in_the_token`).
- 🔒 Any changed byte is refused (`every_changed_byte_is_refused`); cut, padded, garbled tokens too (`garbled_and_cut_tokens_are_refused`).
- 🔒 A token made by hand with the public key but with odd contents (padding, kind, length, not a URL) is refused (`a_token_made_with_the_public_key_but_odd_contents_is_refused`).
- Every token has the same size, and each sealing differs, so contacts can't link tokens and the size doesn't tell the kind (`every_token_has_the_same_size_and_each_seal_differs`).
- A retired key still opens its tokens while it is kept (`an_old_key_still_opens_while_it_is_kept`).
- Keys and addresses never print (`keys_round_trip_as_hex_and_never_print`).
- No `unsafe` (`#![forbid(unsafe_code)]`).

## Errors
`TokenError`: `Malformed` (not a token; a phone doesn't keep it), `UnknownKey` (sealed to a key the server dropped: the owner must re-seal), `Forged`, `BadAddress`.

## Testing
- Unit tests: `src/tests.rs`.
- Used end to end in `firl-wake-server`'s tests and `firl-node`'s `tests/node.rs`.
- Run: `cd core && cargo test -p firl-wake`.

## Related flows & ADRs
- Flows: `docs/architecture/flows/send-message.md`.
- ADRs: 0007, 0046.
