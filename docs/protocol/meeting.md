# Meeting by touch: the touch and the handshake

ADR 0045 (roadmap 2.3). Code: `core/crates/firl-meet`. Format version **1**
(`MEET_VERSION`), separate from the record protocol version (still 1): only
the two phones that meet read these bytes, and nothing here is stored.

All encodings are postcard, decoded canonically (re-encoding must give the
same bytes, `wire-format.md`). Hashes are BLAKE3 over a domain label then
fixed-length parts (`firl_crypto::hash`).

## The touch
What each phone gives the other over Bluetooth (ADR 0068; NFC, ADR 0037, in dev builds), at most 512 bytes
(about 100 in practice):

| Field | Type | Meaning |
|---|---|---|
| `version` | u8 | 1 |
| `commitment` | [u8; 32] | `H("firl/meet/commit/1" ‖ e)`, `e` the phone's one-time X25519 Noise key |
| `endpoint` | [u8; 32] | iroh endpoint id to dial |
| `relay` | Option<String> (≤ 256 bytes) | relay URL of that endpoint |
| `created_at` | u64 | unix seconds, the maker's clock |

Nothing is signed, nothing is secret. A touch starts a handshake for 60 s by
its owner's clock (another phone's time may be 30 s off either way), once.

## Who dials
After a touch both ways, the phone whose `commitment` is smaller (bytewise)
is the **initiator** (I); the other is the **responder** (R).

## Frames
A meeting message is one request or answer of the `Transport` port
(ADR 0033): `"firl-meet/1"` (11 bytes) ‖ postcard `Msg`, at most 66 KiB
(one Noise message of at most 65,535 bytes and its framing, ADR 0065).
The cert frame of a meeting exchange is `"firl-meet/1"` alone. The first
byte, `f` (0x66), read as a packet frame's version varint is 102, so a
meeting frame is never a packet frame; receivers check the prefix first.

`Msg` (postcard enum, variant index first):

| # | Variant | Fields | From |
|---|---|---|---|
| 0 | `Hello` | `touch: Touch`, `to: Option<[u8; 32]>` (R's commitment) | I |
| 1 | `Commit` | `commitment: [u8; 32]` | R |
| 2 | `Noise` | `session: [u8; 32]` (R's commitment), `bytes` | both |
| 3 | `Sealed` | `session`, `nonce: u64`, `bytes` | both |
| 4 | `Shown` | | R |
| 5 | `Refused` | | both |

## The handshake
```text
I → R  Hello { touch_I, to: Some(c_R) }      R: to = its commitment, touch_I fresh,
                                                touch_I.endpoint = the caller, = the touch it got (if any)
R → I  Commit { c_R }                         I: = c_R from R's touch
I → R  Noise(c_R, XX msg 1: e_I)              R: H(e_I) = touch_I.commitment; exactly 32 bytes
R → I  Noise(c_R, XX msg 2: e_R, ee, s, es, Card_R)   I: H(e_R) = c_R; Card_R checks out
I → R  Noise(c_R, XX msg 3: s, se, Card_I)    R: Card_I checks out
R → I  Shown
```
- Noise protocol name `Noise_XX_25519_ChaChaPoly_SHA256`.
- Prologue: `"firl/meet/1"` ‖ `T`, with
  `T = H("firl/meet/touches/1" ‖ len(touch_I) as u32 BE ‖ touch_I ‖ touch_R)`
  (each touch postcard-encoded).
- `e` is the key the touch committed to; `s` is another one-time key.
- `Card` (Noise payload): `cert: EndpointCert`, `device_keys: DeviceKeys`,
  `attestation: Vec<u8>` (≤ 16 KiB), `profile: Profile` (ADR 0065).
  Checked: both records verify, both name the same identity key,
  `cert.endpoint` is the endpoint of the sender's touch (which the
  connection authenticated), the profile is within its limits, and the
  attestation (none needed in dev builds; required otherwise, ADR 0060).
- `Profile` (ADR 0065): `name: String` (≤ 160 bytes; empty: none; the
  receiver cleans it like a typed name), `photo: Vec<u8>` (empty, or a JPEG
  of ≤ 32 KiB: starts `FF D8 FF`, ends `FF D9`). Not signed: what the
  other phone says about its owner, bound to it by the Noise channel.
- `attestation` bytes (ADR 0060, `firl_attest::encode_android`): `0x01`
  (Android Key Attestation), the number of certificates (1–8), then each
  certificate as a 2-byte big-endian length and its DER, leaf first. Empty
  from a dev phone with a software key. Checked by `firl_attest::verify`:
  the chain to a trusted root (Google's by default), the leaf's key = the
  card's identity key, only the leaf attests, challenge `firl/identity/1`,
  TEE or StrongBox, generated EC P-256 signing key with user
  authentication, locked bootloader and verified OS, and the same app as
  the checking phone's own.

## Emoji
`h = H("firl/meet/emoji/1" ‖ T ‖ e_I ‖ e_R)`; the first 24 bits, 6 at a time
(most significant first), index 4 emoji in the 64-entry table
`firl_meet::emoji::TABLE` (Matrix's SAS emoji, with names).

## After the handshake
`Sealed` messages use the Noise transport keys with explicit nonces (each
sender counts from 0; a receiver reads each nonce once, at most 64). The
plaintext is a postcard `Inner`:

| # | Variant | Fields |
|---|---|---|
| 0 | `Confirm` | `sig: Signature` (MetCert body), `olm: Option<Direct>` (the pairwise Hello, ADR 0024) |
| 1 | `Waiting` | |
| 2 | `Cancel` | |
| 3 | `Ack` | |

A `Confirm` request is answered `Confirm` (the answering phone's owner had
confirmed: both complete) or `Waiting`; `Cancel` is answered `Ack`.

The signed body is the existing `CertBody` (`records.md`): keys in order,
`nonce_x = H("firl/meet/nonce/1" ‖ handshake hash ‖ key_x)[..16]` (the Noise
handshake hash after message 3), `met_at` = the later touch time. People
have 5 minutes after the emoji to confirm.
