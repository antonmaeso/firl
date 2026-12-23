//! What a phone leaves in the public [`Directory`](firl_ports::Directory)
//! (roadmap 2.5, ADR 0047): a **card** made only of records that already
//! exist and are signed on their own (`EndpointCert`, `DeviceKeys`,
//! `RecoveryCert`), sealed so only people who know the slot's key can read
//! it.
//!
//! Two kinds of slot:
//! - the **moved** slot of a recovery key `R`: a recovered phone's card
//!   ("the owner of `R` is now at this key and endpoint");
//! - the **card** slot of an identity key `C`: a contact's own card, left
//!   when it hands a recovered phone its old key, so the new phone gets
//!   `C`'s encryption keys and endpoint.
//!
//! Slot and sealing key are both derived from the public key, so only
//! people who already know that key (contacts, fellow group members) can
//! find or read a card; the directory and anyone crawling it see random
//! bytes. Anyone who knows the key can also **write** there, so nothing
//! found is trusted: every record in a card is checked, and the caller
//! decides what a card may prove.

use crate::identity::random_bytes;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use firl_ports::{Slot, MAX_DIRECTORY_VALUE};
use firl_protocol::records::{
    Authority, DeviceKeys, EndpointCert, KeyChangeCancel, KeyRotation, RecoveryCert,
};
use firl_protocol::{decode_canonical, encode, ProtocolVersion};
use firl_types::PublicKey;
use serde::{Deserialize, Serialize};

/// A recovered phone publishes its moved card for this long after the
/// recovery (30 days); contacts ignore older ones.
pub const MOVED_CARD_SECS: u64 = 30 * 24 * 60 * 60;

/// A card dated further ahead than this (5 minutes) is ignored.
pub const FUTURE_SLACK_SECS: u64 = 5 * 60;

const NONCE_LEN: usize = 12;

/// The directory a phone uses (in every build, not only dev): the public
/// Mainline DHT, joined through `bootstrap` nodes (`host:port`, e.g. one on
/// the user's own relay machine) if given, else through Mainline's usual
/// ones. Starts a DHT client (its own thread, a UDP socket); fails only if
/// that can't start.
#[cfg(feature = "host")]
pub fn mainline(
    bootstrap: Option<&[String]>,
) -> std::io::Result<std::sync::Arc<dyn firl_ports::Directory>> {
    let d = match bootstrap {
        Some(b) => firl_net_iroh::MainlineDirectory::with_bootstrap(b),
        None => firl_net_iroh::MainlineDirectory::public(),
    }?;
    Ok(std::sync::Arc::new(d))
}

/// A phone's card: how to reach it and talk to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// Format version (the protocol's).
    pub version: ProtocolVersion,
    /// Its endpoint, signed by its identity key.
    pub endpoint: EndpointCert,
    /// Its encryption keys, signed by its identity key.
    pub keys: DeviceKeys,
    /// Its recovery cert (in a moved card: signed by the recovery key too).
    pub recovery: Option<RecoveryCert>,
}

impl Card {
    /// The identity it is about.
    pub fn id(&self) -> PublicKey {
        self.keys.key
    }

    /// Every record valid and about the same identity.
    fn holds_together(&self) -> bool {
        let id = self.keys.key;
        self.version.check().is_ok()
            && self.keys.verify().is_ok()
            && self.endpoint.verify().is_ok()
            && self.endpoint.identity == id
            && self
                .recovery
                .as_ref()
                .is_none_or(|r| r.body.key == id && r.verify().is_ok())
    }
}

/// Which kind of slot.
#[derive(Clone, Copy)]
pub enum Kind {
    /// A recovery key's moved card.
    Moved,
    /// An identity key's own card.
    Own,
}

impl Kind {
    fn labels(self) -> (&'static [u8], &'static [u8]) {
        match self {
            Kind::Moved => (b"firl/directory/moved/v1", b"firl/directory/moved-seal/v1"),
            Kind::Own => (b"firl/directory/card/v1", b"firl/directory/card-seal/v1"),
        }
    }
}

/// The slot for `key`.
pub fn slot(kind: Kind, key: &PublicKey) -> Slot {
    firl_crypto::hash(&[kind.labels().0, key.as_bytes()])
}

fn cipher(kind: Kind, key: &PublicKey) -> ChaCha20Poly1305 {
    let k = firl_crypto::hash(&[kind.labels().1, key.as_bytes()]);
    ChaCha20Poly1305::new(&k.into())
}

/// `card` sealed for `kind`'s slot of `key`: nonce ‖ ciphertext. `None` if
/// it is too large for the directory (a very long relay URL).
pub fn seal(kind: Kind, key: &PublicKey, card: &Card) -> Option<(Slot, Vec<u8>)> {
    let slot = slot(kind, key);
    let value = seal_raw(&cipher(kind, key), &slot, &encode(card))?;
    Some((slot, value))
}

/// The vouched slot of lost key `lost` and recovery friend `friend`
/// (ADR 0063): where the rotation the friends signed is left.
pub fn vouched_slot(lost: &PublicKey, friend: &PublicKey) -> Slot {
    firl_crypto::hash(&[
        b"firl/directory/vouched/v1",
        lost.as_bytes(),
        friend.as_bytes(),
    ])
}

fn vouched_cipher(lost: &PublicKey) -> ChaCha20Poly1305 {
    let k = firl_crypto::hash(&[b"firl/directory/vouched-seal/v1", lost.as_bytes()]);
    ChaCha20Poly1305::new(&k.into())
}

/// A vouched card (ADR 0063): only the rotation; the new phone's own card
/// gives its keys and endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct VouchedCard {
    version: ProtocolVersion,
    rotation: KeyRotation,
}

/// `rotation` sealed for the vouched slot of its old key and `friend`.
pub fn seal_vouched(friend: &PublicKey, rotation: &KeyRotation) -> Option<(Slot, Vec<u8>)> {
    let lost = rotation.body.old;
    let slot = vouched_slot(&lost, friend);
    let card = VouchedCard {
        version: ProtocolVersion::CURRENT,
        rotation: rotation.clone(),
    };
    let value = seal_raw(&vouched_cipher(&lost), &slot, &encode(&card))?;
    Some((slot, value))
}

/// The rotations of `lost` found in `slot` (one of its vouched slots) that
/// open and verify on their own. Whether they count is the caller's check.
pub fn open_vouched(lost: &PublicKey, slot: &Slot, values: &[Vec<u8>]) -> Vec<KeyRotation> {
    open_raw(&vouched_cipher(lost), slot, values)
        .filter_map(|plain| decode_canonical::<VouchedCard>(&plain).ok())
        .filter(|c| c.version.check().is_ok())
        .map(|c| c.rotation)
        .filter(|r| r.body.old == *lost && r.verify().is_ok())
        .collect()
}

/// The words-move slot of `lost` under its recovery key `recovery` (ADR
/// 0069). Anyone who knows the old key and R can find it; nothing there is
/// trusted without the signatures (ADR 0047 K110).
pub fn words_move_slot(lost: &PublicKey, recovery: &PublicKey) -> Slot {
    firl_crypto::hash(&[
        b"firl/directory/words-move/v1",
        lost.as_bytes(),
        recovery.as_bytes(),
    ])
}

fn words_move_cipher(lost: &PublicKey, recovery: &PublicKey) -> ChaCha20Poly1305 {
    let k = firl_crypto::hash(&[
        b"firl/directory/words-move-seal/v1",
        lost.as_bytes(),
        recovery.as_bytes(),
    ]);
    ChaCha20Poly1305::new(&k.into())
}

/// A words move (`Authority::Words(recovery)`) sealed for its slot. The
/// rotation carries its own signatures, which readers check.
pub fn seal_words_move(rotation: &KeyRotation) -> Option<(Slot, Vec<u8>)> {
    let Authority::Words(r) = rotation.body.authority else {
        return None;
    };
    let lost = rotation.body.old;
    let slot = words_move_slot(&lost, &r);
    let value = seal_raw(&words_move_cipher(&lost, &r), &slot, &encode(rotation))?;
    Some((slot, value))
}

/// The words moves of `lost` under `recovery` found in `slot` that open and
/// verify on their own. Whether they count (the 48-hour wait) is the caller's.
pub fn open_words_moves(
    lost: &PublicKey,
    recovery: &PublicKey,
    slot: &Slot,
    values: &[Vec<u8>],
) -> Vec<KeyRotation> {
    if *slot != words_move_slot(lost, recovery) {
        return Vec::new();
    }
    open_raw(&words_move_cipher(lost, recovery), slot, values)
        .filter_map(|plain| decode_canonical::<KeyRotation>(&plain).ok())
        .filter(|r| {
            r.body.old == *lost
                && matches!(r.body.authority, Authority::Words(x) if x == *recovery)
                && r.verify().is_ok()
        })
        .collect()
}

fn vouched_cancel_cipher(lost: &PublicKey) -> ChaCha20Poly1305 {
    let k = firl_crypto::hash(&[b"firl/directory/vouched-cancel-seal/v1", lost.as_bytes()]);
    ChaCha20Poly1305::new(&k.into())
}

/// `cancel` (the old key's cancel of a move from `lost`, K153) sealed for
/// the vouched slot of `lost` and `friend`. Its own key, so the rotations
/// and the cancels in those slots never open as each other.
pub fn seal_vouched_cancel(
    friend: &PublicKey,
    lost: &PublicKey,
    cancel: &KeyChangeCancel,
) -> Option<(Slot, Vec<u8>)> {
    let slot = vouched_slot(lost, friend);
    let value = seal_raw(&vouched_cancel_cipher(lost), &slot, &encode(cancel))?;
    Some((slot, value))
}

/// The cancels of `lost` found in `slot` that open and verify on their own.
pub fn open_vouched_cancels(
    lost: &PublicKey,
    slot: &Slot,
    values: &[Vec<u8>],
) -> Vec<KeyChangeCancel> {
    open_raw(&vouched_cancel_cipher(lost), slot, values)
        .filter_map(|plain| decode_canonical::<KeyChangeCancel>(&plain).ok())
        .filter(|c| c.key == *lost && c.verify().is_ok())
        .collect()
}

fn words_cancel_cipher(lost: &PublicKey, recovery: &PublicKey) -> ChaCha20Poly1305 {
    let k = firl_crypto::hash(&[
        b"firl/directory/words-cancel-seal/v1",
        lost.as_bytes(),
        recovery.as_bytes(),
    ]);
    ChaCha20Poly1305::new(&k.into())
}

/// `cancel` (the old key's cancel of a words move from `lost`, ADR 0069)
/// sealed for the words-move slot of `lost` and `recovery`. Its own key, so
/// it never opens as a rotation there, nor as a vouched cancel.
pub fn seal_words_cancel(
    lost: &PublicKey,
    recovery: &PublicKey,
    cancel: &KeyChangeCancel,
) -> Option<(Slot, Vec<u8>)> {
    let slot = words_move_slot(lost, recovery);
    let value = seal_raw(&words_cancel_cipher(lost, recovery), &slot, &encode(cancel))?;
    Some((slot, value))
}

/// The cancels of `lost` under `recovery` found in `slot` that open and
/// verify on their own. Whether they count is the caller's check.
pub fn open_words_cancels(
    lost: &PublicKey,
    recovery: &PublicKey,
    slot: &Slot,
    values: &[Vec<u8>],
) -> Vec<KeyChangeCancel> {
    if *slot != words_move_slot(lost, recovery) {
        return Vec::new();
    }
    open_raw(&words_cancel_cipher(lost, recovery), slot, values)
        .filter_map(|plain| decode_canonical::<KeyChangeCancel>(&plain).ok())
        .filter(|c| c.key == *lost && c.verify().is_ok())
        .collect()
}

fn seal_raw(c: &ChaCha20Poly1305, slot: &Slot, plain: &[u8]) -> Option<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = random_bytes();
    let sealed = c
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: plain,
                aad: slot,
            },
        )
        .ok()?;
    let mut out = nonce.to_vec();
    out.extend(sealed);
    (out.len() <= MAX_DIRECTORY_VALUE).then_some(out)
}

fn open_raw<'a>(
    c: &'a ChaCha20Poly1305,
    slot: &'a Slot,
    values: &'a [Vec<u8>],
) -> impl Iterator<Item = Vec<u8>> + 'a {
    values
        .iter()
        .filter(|v| v.len() > NONCE_LEN && v.len() <= MAX_DIRECTORY_VALUE)
        .filter_map(move |v| {
            let (nonce, sealed) = v.split_at(NONCE_LEN);
            let nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
            c.decrypt(
                &Nonce::from(nonce),
                Payload {
                    msg: sealed,
                    aad: slot,
                },
            )
            .ok()
        })
}

/// The cards among `values` (found in `kind`'s slot of `key`) that open and
/// hold together. Anything else is dropped unread.
pub fn open(kind: Kind, key: &PublicKey, values: &[Vec<u8>]) -> Vec<Card> {
    let slot = slot(kind, key);
    let c = cipher(kind, key);
    open_raw(&c, &slot, values)
        .filter_map(|plain| decode_canonical::<Card>(&plain).ok())
        .filter(Card::holds_together)
        .collect()
}

/// The newest moved card among `cards` that shows the owner of `old` (a
/// contact, with recovery cert `old_cert`) moved: a recovery cert signed by
/// the same recovery key, for another key, made no earlier than `old_cert`
/// (so a card from before the move this phone knows of is refused; times
/// are whole seconds, so the same second counts), not older than
/// [`MOVED_CARD_SECS`] and not from the future.
pub fn newest_move(cards: Vec<Card>, old_cert: &RecoveryCert, now: u64) -> Option<Card> {
    let r = old_cert.body.recovery?;
    cards
        .into_iter()
        .filter(|c| {
            let Some(rc) = &c.recovery else { return false };
            let made = rc.body.created_at;
            rc.body.recovery == Some(r)
                && rc.body.key != old_cert.body.key
                && made >= old_cert.body.created_at
                && made.saturating_add(MOVED_CARD_SECS) >= now
                && made <= now.saturating_add(FUTURE_SLACK_SECS)
        })
        .max_by_key(|c| c.recovery.as_ref().map(|r| r.body.created_at))
}

/// The newest own card of `who` among `cards` (by its endpoint cert).
pub fn newest_own(cards: Vec<Card>, who: PublicKey) -> Option<Card> {
    cards
        .into_iter()
        .filter(|c| c.id() == who)
        .max_by_key(|c| c.endpoint.created_at)
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use firl_crypto::recovery::RecoverySecret;
    use firl_ports::DeviceSigner;
    use firl_ports::SoftwareSigner;
    use firl_protocol::records::RecoveryBody;

    const NOW: u64 = 1_800_000_000;

    fn card(signer: &SoftwareSigner, secret: &RecoverySecret, at: u64, relay: usize) -> Card {
        let id = signer.public_key();
        let keys = firl_engine::sessions::Sessions::new(id)
            .device_keys(at, |b| signer.sign(b))
            .unwrap();
        let endpoint =
            EndpointCert::sign(id, [7; 32], Some("r".repeat(relay)), at, |b| signer.sign(b))
                .unwrap();
        let body = RecoveryBody {
            version: ProtocolVersion::CURRENT,
            key: id,
            recovery: Some(secret.public_key()),
            friends: Vec::new(),
            created_at: at,
        };
        let recovery = RecoveryCert::sign(
            body,
            |b| signer.sign(b),
            |b| Ok(secret.sign(b).expect("infallible")),
        )
        .unwrap();
        Card {
            version: ProtocolVersion::CURRENT,
            endpoint,
            keys,
            recovery: Some(recovery),
        }
    }

    #[test]
    fn a_card_opens_only_with_the_key_it_was_sealed_for() {
        let (s, r) = (
            SoftwareSigner::generate(),
            RecoverySecret::from_entropy([1; 32]),
        );
        let c = card(&s, &r, NOW, 20);
        let rk = r.public_key();
        let (slot_m, v) = seal(Kind::Moved, &rk, &c).unwrap();
        assert_eq!(slot_m, slot(Kind::Moved, &rk));
        assert_eq!(
            open(Kind::Moved, &rk, std::slice::from_ref(&v)),
            vec![c.clone()]
        );
        // Another key, or the other kind of slot, reads nothing.
        let other = RecoverySecret::from_entropy([2; 32]).public_key();
        assert!(open(Kind::Moved, &other, std::slice::from_ref(&v)).is_empty());
        assert!(open(Kind::Own, &rk, std::slice::from_ref(&v)).is_empty());
        assert_ne!(slot(Kind::Own, &rk), slot_m);
        // A flipped bit, or garbage, is dropped.
        let mut bad = v.clone();
        bad[20] ^= 1;
        assert!(open(Kind::Moved, &rk, &[bad, vec![0; 5], Vec::new()]).is_empty());
        // The slot doesn't show the key.
        assert!(!slot_m
            .windows(8)
            .any(|w| rk.as_bytes().windows(8).any(|k| k == w)));
    }

    #[test]
    fn the_largest_relay_url_still_fits() {
        let (s, r) = (
            SoftwareSigner::generate(),
            RecoverySecret::from_entropy([1; 32]),
        );
        let c = card(&s, &r, NOW, firl_protocol::records::MAX_RELAY_URL);
        assert!(seal(Kind::Moved, &r.public_key(), &c).is_some());
    }

    #[test]
    fn a_card_whose_records_dont_match_is_dropped() {
        let (s, r) = (
            SoftwareSigner::generate(),
            RecoverySecret::from_entropy([1; 32]),
        );
        let other = SoftwareSigner::generate();
        let mut c = card(&s, &r, NOW, 10);
        c.keys = card(&other, &r, NOW, 10).keys;
        let rk = r.public_key();
        let (_, v) = seal(Kind::Moved, &rk, &c).unwrap();
        assert!(open(Kind::Moved, &rk, &[v]).is_empty());
    }

    #[test]
    fn only_a_newer_fresh_move_by_the_same_recovery_key_counts() {
        let r = RecoverySecret::from_entropy([1; 32]);
        let old_phone = SoftwareSigner::generate();
        let old_cert = card(&old_phone, &r, NOW - 1000, 10).recovery.unwrap();
        let new = SoftwareSigner::generate();
        let good = card(&new, &r, NOW, 10);
        assert_eq!(
            newest_move(vec![good.clone()], &old_cert, NOW),
            Some(good.clone())
        );
        // The old phone's own card is no move.
        let own = card(&old_phone, &r, NOW, 10);
        assert_eq!(newest_move(vec![own], &old_cert, NOW), None);
        // Older than the cert we know: a replay.
        let replay = card(&new, &r, NOW - 2000, 10);
        assert_eq!(newest_move(vec![replay], &old_cert, NOW), None);
        // Stale, or from the future.
        assert_eq!(
            newest_move(vec![good.clone()], &old_cert, NOW + MOVED_CARD_SECS + 1),
            None
        );
        let ahead = card(&new, &r, NOW + 3600, 10);
        assert_eq!(newest_move(vec![ahead], &old_cert, NOW), None);
        // Signed by another recovery key.
        let forged = card(&new, &RecoverySecret::from_entropy([9; 32]), NOW, 10);
        assert_eq!(newest_move(vec![forged], &old_cert, NOW), None);
        // The newest of several wins.
        let newer = card(&SoftwareSigner::generate(), &r, NOW + 10, 10);
        assert_eq!(
            newest_move(vec![good, newer.clone()], &old_cert, NOW + 20),
            Some(newer)
        );
    }
}

#[cfg(test)]
mod words_slot_tests {
    use super::*;
    use firl_crypto::words::scalar_from_random;
    use firl_crypto::words_protocol::{recovery_public_key, sign_with_secret};
    use firl_ports::{DeviceSigner, SoftwareSigner};
    use firl_protocol::records::{KeyChangeCancel, RotationBody};

    /// A words move from `old` to `new`, signed by `s` for recovery key R = s*G.
    fn words_move(
        old: &SoftwareSigner,
        new: &SoftwareSigner,
        s_seed: u8,
    ) -> (KeyRotation, PublicKey) {
        let s = scalar_from_random(&[s_seed; 32]).unwrap();
        let r = recovery_public_key(&s);
        let body = RotationBody {
            version: ProtocolVersion::CURRENT,
            old: old.public_key(),
            new: new.public_key(),
            created_at: 1_800_000_000,
            authority: Authority::Words(r),
        };
        let rot = KeyRotation::sign(body, |k, b| {
            if k == r {
                sign_with_secret(&s, b).ok_or(())
            } else {
                Ok(new.sign(b).unwrap())
            }
        })
        .unwrap();
        (rot, r)
    }

    #[test]
    fn a_sealed_words_move_opens_only_for_its_old_key_and_recovery_key() {
        let old = SoftwareSigner::generate();
        let new = SoftwareSigner::generate();
        let (rot, r) = words_move(&old, &new, 7);
        let (slot, value) = seal_words_move(&rot).unwrap();
        assert_eq!(slot, words_move_slot(&old.public_key(), &r));
        let found = open_words_moves(&old.public_key(), &r, &slot, std::slice::from_ref(&value));
        assert_eq!(found, vec![rot.clone()]);
        // Another recovery key, or another old key, finds nothing in that slot.
        let other_r = recovery_public_key(&scalar_from_random(&[9; 32]).unwrap());
        assert!(open_words_moves(
            &old.public_key(),
            &other_r,
            &slot,
            std::slice::from_ref(&value)
        )
        .is_empty());
        let stranger = SoftwareSigner::generate().public_key();
        assert!(open_words_moves(&stranger, &r, &slot, &[value]).is_empty());
    }

    #[test]
    fn a_forged_words_move_in_the_slot_is_dropped() {
        let old = SoftwareSigner::generate();
        let new = SoftwareSigner::generate();
        let (rot, r) = words_move(&old, &new, 7);
        // A writer who knows old and R seals a move signed by another secret.
        let forger_s = scalar_from_random(&[8; 32]).unwrap();
        let body = rot.body.clone();
        let forged = KeyRotation::sign(body, |k, b| {
            if k == r {
                sign_with_secret(&forger_s, b).ok_or(())
            } else {
                Ok(new.sign(b).unwrap())
            }
        })
        .unwrap_or_else(|_| panic!("the forger can build a rotation with its own key"));
        // The rotation itself does not verify, since R's signature is wrong.
        assert!(forged.verify().is_err());
        let slot = words_move_slot(&old.public_key(), &r);
        let plain = encode(&forged);
        let value = seal_raw(&words_move_cipher(&old.public_key(), &r), &slot, &plain).unwrap();
        assert!(open_words_moves(&old.public_key(), &r, &slot, &[value]).is_empty());
    }

    #[test]
    fn a_move_sealed_under_the_wrong_slot_is_not_read() {
        let old = SoftwareSigner::generate();
        let new = SoftwareSigner::generate();
        let (rot, r) = words_move(&old, &new, 7);
        let (_, value) = seal_words_move(&rot).unwrap();
        let wrong = words_move_slot(
            &old.public_key(),
            &recovery_public_key(&scalar_from_random(&[1; 32]).unwrap()),
        );
        assert!(open_words_moves(&old.public_key(), &r, &wrong, &[value]).is_empty());
    }

    /// The old phone's cancel of a words move, signed by its own key.
    fn cancel_by(old: &SoftwareSigner) -> KeyChangeCancel {
        KeyChangeCancel::sign(old.public_key(), 1_800_000_100, |b| {
            Ok::<_, ()>(old.sign(b).unwrap())
        })
        .unwrap()
    }

    #[test]
    fn a_cancel_in_the_words_slot_opens_only_for_its_old_key_and_recovery_key() {
        let old = SoftwareSigner::generate();
        let new = SoftwareSigner::generate();
        let (_, r) = words_move(&old, &new, 7);
        let cancel = cancel_by(&old);
        let (slot, value) = seal_words_cancel(&old.public_key(), &r, &cancel).unwrap();
        assert_eq!(slot, words_move_slot(&old.public_key(), &r));
        assert_eq!(
            open_words_cancels(&old.public_key(), &r, &slot, std::slice::from_ref(&value)),
            vec![cancel.clone()]
        );
        // Another recovery key or another old key finds nothing there.
        let other_r = recovery_public_key(&scalar_from_random(&[9; 32]).unwrap());
        assert!(open_words_cancels(
            &old.public_key(),
            &other_r,
            &slot,
            std::slice::from_ref(&value)
        )
        .is_empty());
        let stranger = SoftwareSigner::generate().public_key();
        assert!(open_words_cancels(&stranger, &r, &slot, std::slice::from_ref(&value)).is_empty());
    }

    #[test]
    fn a_words_cancel_never_opens_as_a_move_or_as_a_vouched_cancel() {
        let old = SoftwareSigner::generate();
        let new = SoftwareSigner::generate();
        let (_, r) = words_move(&old, &new, 7);
        let (slot, value) = seal_words_cancel(&old.public_key(), &r, &cancel_by(&old)).unwrap();
        let values = std::slice::from_ref(&value);
        assert!(open_words_moves(&old.public_key(), &r, &slot, values).is_empty());
        assert!(open_vouched_cancels(&old.public_key(), &slot, values).is_empty());
    }

    #[test]
    fn a_cancel_in_the_wrong_slot_is_not_read() {
        let old = SoftwareSigner::generate();
        let new = SoftwareSigner::generate();
        let (_, r) = words_move(&old, &new, 7);
        let (_, value) = seal_words_cancel(&old.public_key(), &r, &cancel_by(&old)).unwrap();
        let wrong = words_move_slot(
            &old.public_key(),
            &recovery_public_key(&scalar_from_random(&[1; 32]).unwrap()),
        );
        assert!(open_words_cancels(&old.public_key(), &r, &wrong, &[value]).is_empty());
    }
}
