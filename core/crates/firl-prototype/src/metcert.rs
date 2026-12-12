//! Meeting in person.
//!
//! Flow, with Alice and Bob standing next to each other:
//!
//! 1. Both open "Add contact". Each phone shows a QR code containing its
//!    public key, a fresh random nonce and the time ([`QrPayload`]).
//! 2. They scan each other's codes ([`Exchange::scan`]). A code older than
//!    [`QR_LIFETIME_SECS`] is refused, so old screenshots are useless.
//! 3. Over Bluetooth, each phone signs the same [`CertBody`], which names both
//!    keys and both nonces ([`Exchange::sign`]). Signing is refused if the
//!    Bluetooth signal is too weak, meaning the phones aren't close together.
//! 4. They swap signatures and both store the resulting [`MetCert`]
//!    ([`Exchange::finish`]).
//!
//! A MetCert needs both private keys, so it can't be forged by one side. Both
//! nonces must come from QR codes scanned within a short time window, which
//! makes remote cheating with forwarded screenshots hard. Two people who
//! cooperate to cheat can still do it; no system can fully prevent that.

use crate::identity::{Identity, PublicId};
use firl_crypto::Signature;
use firl_ports::SignError;
use firl_protocol::{signing_bytes, Domain, ProtocolVersion, Record, RecordKind};
use serde::{Deserialize, Serialize};

/// How long a QR code stays valid, in seconds.
pub const QR_LIFETIME_SECS: u64 = 30;
/// Weakest Bluetooth signal (RSSI, dBm) accepted. About 1-2 metres.
pub const MIN_BLE_RSSI: i16 = -75;

impl Record for MetCert {
    const KIND: RecordKind = RecordKind::MetCert;
    fn version(&self) -> ProtocolVersion {
        self.body.version
    }
}

/// What the QR code on screen contains.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QrPayload {
    pub key: PublicId,
    pub nonce: [u8; 16],
    pub created_at: u64,
}

/// The statement both people sign: "a and b met".
/// `a` is always the smaller key, so both phones build identical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertBody {
    /// Protocol version this meeting was signed under.
    pub version: ProtocolVersion,
    pub a: PublicId,
    pub b: PublicId,
    pub nonce_a: [u8; 16],
    pub nonce_b: [u8; 16],
    pub met_at: u64,
}

impl CertBody {
    /// The bytes both people sign (`firl_protocol::signing_bytes`).
    pub fn signing_bytes(&self) -> Vec<u8> {
        signing_bytes(Domain::MetCert, self.version, self)
    }
}

/// Proof that two people met, signed by both of them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetCert {
    pub body: CertBody,
    pub sig_a: Signature,
    pub sig_b: Signature,
}

impl MetCert {
    /// Both signatures are valid and the keys are in canonical order.
    pub fn verify(&self) -> bool {
        let bytes = self.body.signing_bytes();
        self.body.version.is_supported()
            && self.body.a < self.body.b
            && self.body.a.verify(&bytes, &self.sig_a)
            && self.body.b.verify(&bytes, &self.sig_b)
    }

    /// Does this cert say `x` and `y` met (in either order)?
    pub fn connects(&self, x: PublicId, y: PublicId) -> bool {
        (self.body.a == x && self.body.b == y) || (self.body.a == y && self.body.b == x)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeError {
    /// The scanned QR code is older than [`QR_LIFETIME_SECS`] (e.g. a screenshot).
    QrExpired,
    /// Scanned your own code.
    OwnCode,
    /// Tried to sign before scanning the other person's code.
    NotScanned,
    /// Bluetooth signal too weak: the phones aren't next to each other.
    TooFarApart,
    /// The other side's signature doesn't match.
    BadSignature,
    /// This phone's key refused to sign (e.g. the user didn't authenticate).
    SigningFailed(SignError),
}

/// One in-progress "add contact" session on one phone.
pub struct Exchange {
    my_qr: QrPayload,
    their_qr: Option<QrPayload>,
}

impl Exchange {
    /// Step 1: open "add contact" and get the QR code to display.
    pub fn start(me: &Identity, now: u64) -> Self {
        let nonce: [u8; 16] = crate::identity::random_bytes();
        Exchange {
            my_qr: QrPayload {
                key: me.id(),
                nonce,
                created_at: now,
            },
            their_qr: None,
        }
    }

    pub fn qr(&self) -> &QrPayload {
        &self.my_qr
    }

    /// Step 2: scan the other person's QR code.
    pub fn scan(&mut self, theirs: QrPayload, now: u64) -> Result<(), ExchangeError> {
        if theirs.key == self.my_qr.key {
            return Err(ExchangeError::OwnCode);
        }
        if !fresh(&theirs, now) {
            return Err(ExchangeError::QrExpired);
        }
        self.their_qr = Some(theirs);
        Ok(())
    }

    /// Step 3 (over Bluetooth): sign the shared statement.
    pub fn sign(&self, me: &Identity, now: u64, ble_rssi: i16) -> Result<Signature, ExchangeError> {
        let body = self.body()?;
        if !fresh(&self.my_qr, now) || !fresh(self.their_qr.as_ref().unwrap(), now) {
            return Err(ExchangeError::QrExpired);
        }
        if ble_rssi < MIN_BLE_RSSI {
            return Err(ExchangeError::TooFarApart);
        }
        me.sign(&body.signing_bytes())
            .map_err(ExchangeError::SigningFailed)
    }

    /// Step 4: combine both signatures into the certificate.
    pub fn finish(
        &self,
        my_sig: Signature,
        their_sig: Signature,
    ) -> Result<MetCert, ExchangeError> {
        let body = self.body()?;
        let (sig_a, sig_b) = if body.a == self.my_qr.key {
            (my_sig, their_sig)
        } else {
            (their_sig, my_sig)
        };
        let cert = MetCert { body, sig_a, sig_b };
        if cert.verify() {
            Ok(cert)
        } else {
            Err(ExchangeError::BadSignature)
        }
    }

    fn body(&self) -> Result<CertBody, ExchangeError> {
        let theirs = self.their_qr.as_ref().ok_or(ExchangeError::NotScanned)?;
        let mine = &self.my_qr;
        let (first, second) = if mine.key < theirs.key {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        Ok(CertBody {
            version: ProtocolVersion::CURRENT,
            a: first.key,
            b: second.key,
            nonce_a: first.nonce,
            nonce_b: second.nonce,
            met_at: mine.created_at.max(theirs.created_at),
        })
    }
}

fn fresh(qr: &QrPayload, now: u64) -> bool {
    now >= qr.created_at && now - qr.created_at <= QR_LIFETIME_SECS
}

/// The first pair of members (if any) with no MetCert between them.
/// A group is only allowed when this returns `None`.
pub fn missing_meeting(members: &[PublicId], certs: &[MetCert]) -> Option<(PublicId, PublicId)> {
    for (i, &x) in members.iter().enumerate() {
        for &y in &members[i + 1..] {
            if !certs.iter().any(|c| c.connects(x, y) && c.verify()) {
                return Some((x, y));
            }
        }
    }
    None
}
