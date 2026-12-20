//! The sender's side of friend mailboxes (ADR 0043 §8): checking a holder's
//! receipt before counting a blob as kept.

use firl_types::{PublicKey, Signature};

/// Whether `sig` is `holder`'s receipt that it keeps `sealed` until
/// `held_until`. A receipt for other bytes, another time, or another
/// holder's key doesn't pass.
pub fn receipt_is_valid(
    holder: &PublicKey,
    sealed: &[u8],
    held_until: u64,
    sig: &Signature,
) -> bool {
    let msg = firl_mailbox::receipt_message(sealed, held_until);
    firl_crypto::verify(holder, &msg, sig).is_ok()
}
