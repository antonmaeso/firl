//! # firl-attest
//!
//! Checks that a phone's identity key lives in secure hardware, made by the
//! same app (PLAN.md 3.4, ADR 0003, ADR 0060): the other phone's key
//! attestation, checked at every meeting in release builds, and this
//! phone's own, checked when it opens.
//!
//! Today one kind of proof exists: an **Android Key Attestation**
//! certificate chain. [`verify`] checks, offline:
//! 1. each certificate is signed by the next, names chained, and the last
//!    one's key is a trusted root ([`Anchors`]: Google's two hardware
//!    attestation roots by default; others can be added), and every
//!    certificate above the leaf was valid when the key was made (the
//!    creation time in the attestation, or the time handed in if that is
//!    absent or later; the root's dates from our own copy when we hold it);
//! 2. no serial number in the chain is on the [`Policy::revoked`] list;
//! 3. only the first (leaf) certificate holds an attestation extension, so
//!    a hardware key that signs a fake certificate below itself is refused;
//! 4. the leaf's key **is** the identity key;
//! 5. the extension says: attestation version 3 or later; key and
//!    attestation in a TEE or StrongBox; challenge [`CHALLENGE`]; made
//!    inside the hardware (not imported); an EC P-256 signing key that
//!    needs the owner's authentication; a locked bootloader with a verified
//!    OS (or a self-signed OS whose boot key the policy lists, e.g.
//!    GrapheneOS);
//! 6. the app that made it is the policy's ([`Policy::app`]): the same
//!    package and signing certificates as this phone's own app.
//!
//! Sans-IO: no network, clock or randomness. The time is handed in. The
//! leaf's dates aren't checked (Android writes unreliable ones; revocation
//! is the check for a leaf that should no longer count).
//!
//! The checks run behind [`Verifier`], so another kind of proof (Apple App
//! Attest, ADR 0038) or other roots fit without changing the meeting.

mod cert;
mod der;
mod key_description;

use cert::{spki_parts, Cert};
use firl_types::PublicKey;
use key_description::{tag, KeyDescription};
pub use key_description::{AppId, Level};
use std::collections::BTreeSet;

/// The attestation challenge the app sets when it makes the identity key.
/// Android fixes it when the key is made, so it can't change per meeting
/// (ADR 0060: the leaf names the key, and the key signs the meeting).
pub const CHALLENGE: &[u8] = b"firl/identity/1";

/// Longest proof read, in bytes (the meeting card's limit).
pub const MAX_PROOF: usize = 16 * 1024;
/// Most certificates in a chain.
pub const MAX_CHAIN: usize = 8;
/// The proof's first byte: an Android Key Attestation chain, format 1.
pub const ANDROID_KEY_ATTESTATION: u8 = 1;

/// Google's hardware attestation root (RSA 4096; the 2016, 2019 and 2022
/// certificates share its key), from <https://android.googleapis.com/attestation/root>.
const GOOGLE_RSA_ROOT: &[u8] = include_bytes!("roots/google-rsa-f92009e853b6b045.der");
/// Google's "Key Attestation CA1" root (P-384, 2025), same source.
const GOOGLE_EC_ROOT: &[u8] = include_bytes!("roots/google-key-attestation-ca1.der");

/// Puts a certificate chain (leaf first, DER) into the bytes a meeting
/// card carries: [`ANDROID_KEY_ATTESTATION`], the count, then each
/// certificate with a 2-byte big-endian length. `None` if it doesn't fit
/// ([`MAX_CHAIN`], [`MAX_PROOF`]) or is empty.
pub fn encode_android(chain: &[Vec<u8>]) -> Option<Vec<u8>> {
    if chain.is_empty() || chain.len() > MAX_CHAIN {
        return None;
    }
    let mut out = vec![ANDROID_KEY_ATTESTATION, chain.len() as u8];
    for c in chain {
        let len = u16::try_from(c.len()).ok()?;
        out.extend(len.to_be_bytes());
        out.extend(c);
    }
    (out.len() <= MAX_PROOF).then_some(out)
}

/// The certificates of an Android proof.
fn decode_android(proof: &[u8]) -> Result<Vec<&[u8]>, Refusal> {
    if proof.len() > MAX_PROOF {
        return Err(Refusal::Malformed);
    }
    match proof {
        [] => Err(Refusal::Missing),
        [ANDROID_KEY_ATTESTATION, n, rest @ ..] if (1..=MAX_CHAIN).contains(&usize::from(*n)) => {
            let mut rest = rest;
            let mut out = Vec::new();
            for _ in 0..*n {
                let (len, tail) = rest.split_first_chunk::<2>().ok_or(Refusal::Malformed)?;
                let len = usize::from(u16::from_be_bytes(*len));
                if tail.len() < len {
                    return Err(Refusal::Malformed);
                }
                let (c, tail) = tail.split_at(len);
                out.push(c);
                rest = tail;
            }
            if rest.is_empty() {
                Ok(out)
            } else {
                Err(Refusal::Malformed)
            }
        }
        _ => Err(Refusal::Malformed),
    }
}

/// Root keys a chain may end in, each with a name to show and, when we
/// hold the root's certificate, its validity (Unix seconds).
#[derive(Clone, Debug)]
pub struct Anchors {
    keys: Vec<Anchor>,
}

/// One trusted root: its name, its key (SPKI) and its validity, if known.
type Anchor = (String, Vec<u8>, Option<(i64, i64)>);

impl Anchors {
    /// Google's hardware attestation roots: every Google-certified Android
    /// phone (and GrapheneOS on Pixels) chains to one of them.
    pub fn google() -> Anchors {
        let root = |name: &str, der: &[u8]| {
            let c = Cert::parse(der).expect("the built-in root certificates parse (tested)");
            (name.into(), c.spki.to_vec(), c.validity)
        };
        Anchors {
            keys: vec![
                root("Google (RSA)", GOOGLE_RSA_ROOT),
                root("Google Key Attestation CA1", GOOGLE_EC_ROOT),
            ],
        }
    }

    /// No roots: nothing is accepted until some are added.
    pub fn none() -> Anchors {
        Anchors { keys: Vec::new() }
    }

    /// Also trusts the root key `spki` (a DER SubjectPublicKeyInfo), shown
    /// as `name`: e.g. a phone maker that runs its own attestation root.
    pub fn with(mut self, name: &str, spki: Vec<u8>) -> Anchors {
        self.keys.push((name.into(), spki, None));
        self
    }

    /// The anchor's name and, when known, its validity.
    fn find(&self, spki: &[u8]) -> Option<(&str, Option<(i64, i64)>)> {
        self.keys
            .iter()
            .find(|(_, k, _)| k == spki)
            .map(|(n, _, v)| (n.as_str(), *v))
    }
}

/// What [`verify`] accepts.
#[derive(Clone, Debug)]
pub struct Policy {
    /// Trusted roots.
    pub anchors: Anchors,
    /// The app the key must come from; `None` skips this check (only for
    /// checking this phone's own key, whose app is the one asking).
    pub app: Option<AppId>,
    /// Boot keys of other operating systems accepted when the boot state is
    /// "self-signed" (e.g. GrapheneOS's). Empty: only the phone maker's OS.
    pub os_keys: Vec<Vec<u8>>,
    /// Revoked certificate serial numbers (lower-case hex, no leading
    /// zeros, as in Google's attestation status list).
    pub revoked: BTreeSet<String>,
}

impl Policy {
    /// Google's roots, any app, the phone maker's OS only, nothing revoked.
    pub fn google() -> Policy {
        Policy {
            anchors: Anchors::google(),
            app: None,
            os_keys: Vec::new(),
            revoked: BTreeSet::new(),
        }
    }

    /// The same policy, asking for keys made by `app`.
    pub fn for_app(self, app: AppId) -> Policy {
        Policy {
            app: Some(app),
            ..self
        }
    }
}

/// What a proof showed, when it was accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    /// Where the key lives.
    pub level: Level,
    /// The root the chain ends in.
    pub root: String,
    /// The phone maker's OS (`false`: another OS the policy lists).
    pub stock_os: bool,
    /// The app that made the key.
    pub app: AppId,
}

/// Why a proof was refused. Each one is a reason to show developers (and,
/// for this phone's own key, the person).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No proof at all.
    Missing,
    /// Not a proof this version reads, or a certificate it can't read.
    Malformed,
    /// A certificate isn't signed by the next one, or names don't chain.
    BrokenChain,
    /// The chain doesn't end in a trusted root.
    UnknownRoot,
    /// A certificate in the chain was revoked.
    Revoked,
    /// A CA certificate (not the leaf) is expired or not yet valid, or its
    /// dates can't be read.
    Expired,
    /// The attestation is about another key.
    OtherKey,
    /// The leaf has no attestation, or a certificate above it has one.
    NoAttestation,
    /// Attestation older than version 3 (Keymaster 4, made for Android 9).
    /// A phone updated to Android 9 may keep Keymaster 3 (version 2).
    TooOld,
    /// The key (or its attestation) is in software, not secure hardware.
    Software,
    /// Not made with firl's challenge.
    WrongChallenge,
    /// Imported or otherwise not made inside the hardware, or not an EC
    /// P-256 signing key.
    WrongKind,
    /// Not an RSA-2048 decryption key with no padding and exponent 65537
    /// (see [`verify_rsa_decrypt`]).
    WrongUse,
    /// The key has a validity window, or stays unlocked for longer than the
    /// policy allows after one unlock.
    TimeWindow,
    /// The key can be used without the owner unlocking.
    NoUserAuth,
    /// Android older than 11: not a recovery friend's phone (ADR 0069).
    OsTooOld,
    /// The bootloader is unlocked, or the OS isn't verified (rooted or a
    /// custom OS the policy doesn't list).
    UntrustedOs,
    /// Made by another app (or another signer of this app).
    OtherApp,
}

impl Refusal {
    /// A short English reason, for developers and the settings screen.
    pub fn reason(&self) -> &'static str {
        match self {
            Refusal::Missing => "no attestation",
            Refusal::Malformed => "the attestation can't be read",
            Refusal::BrokenChain => "the certificate chain is broken",
            Refusal::UnknownRoot => "the chain doesn't end in a trusted root",
            Refusal::Revoked => "a certificate in the chain was revoked",
            Refusal::Expired => "a certificate above the leaf is expired or not yet valid",
            Refusal::OtherKey => "the attestation is about another key",
            Refusal::NoAttestation => {
                "the certificate holds no attestation (or holds it in the wrong place)"
            }
            Refusal::TooOld => "the phone's key hardware is too old (Keymaster 4 needed: phones made for Android 9 or later)",
            Refusal::Software => "the key isn't in secure hardware",
            Refusal::WrongChallenge => "the key wasn't made by firl",
            Refusal::WrongKind => "the key wasn't made inside the hardware as a P-256 signing key",
            Refusal::WrongUse => "the key isn't an RSA-2048 decryption key with no padding and exponent 65537",
            Refusal::TimeWindow => "the key has a validity window, or stays unlocked after one unlock",
            Refusal::OsTooOld => "Android 11 or later is needed to be a recovery friend",
            Refusal::NoUserAuth => "the key can be used without unlocking the phone",
            Refusal::UntrustedOs => "the bootloader is unlocked or the OS isn't verified",
            Refusal::OtherApp => "the key was made by another app",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for Refusal {}

/// KeyMint values.
const PURPOSE_SIGN: u64 = 2;
const PURPOSE_DECRYPT: u64 = 3;
const ALGORITHM_EC: u64 = 3;
const ALGORITHM_RSA: u64 = 1;
const CURVE_P256: u64 = 1;
const PADDING_NONE: u64 = 1;
const ORIGIN_GENERATED: u64 = 0;
const BOOT_VERIFIED: u64 = 0;
const BOOT_SELF_SIGNED: u64 = 1;

/// The RSA key the words exchange uses (ADR 0069): 2048 bits, e = 65537.
pub const RSA_BITS: u64 = 2048;
/// The public exponent of the RSA key.
pub const RSA_EXPONENT: u64 = 65537;
/// The oldest Android a recovery friend's key may come from (the OS version
/// code: 11.0 is 110000).
pub const MIN_FRIEND_OS_VERSION: u64 = 110_000;

/// Checks the chain (steps 1 to 3 of the crate docs) and returns the root's
/// name. Shared by every kind of key.
fn check_chain(policy: &Policy, certs: &[Cert<'_>], now: u64) -> Result<String, Refusal> {
    // 1. The chain.
    for pair in certs.windows(2) {
        let (child, parent) = (&pair[0], &pair[1]);
        if child.issuer != parent.subject || !child.signed_by(parent.spki) {
            return Err(Refusal::BrokenChain);
        }
    }
    let top = certs.last().ok_or(Refusal::Malformed)?;
    let (root, root_valid) = policy.anchors.find(top.spki).ok_or(Refusal::UnknownRoot)?;
    // 1b. Dates, as they were when the key was made (see the crate docs).
    let now = i64::try_from(now).unwrap_or(i64::MAX);
    let made = match certs[0].key_description {
        Some(ext) => KeyDescription::parse(ext)
            .map_err(|_| Refusal::Malformed)?
            .software
            .int(tag::CREATION_DATETIME)
            .map_err(|_| Refusal::Malformed)?
            .and_then(|ms| i64::try_from(ms / 1000).ok()),
        None => None,
    };
    let at = made.map_or(now, |m| m.min(now));
    let intermediates = certs.get(1..certs.len().saturating_sub(1)).unwrap_or(&[]);
    for ca in intermediates {
        let (not_before, not_after) = ca.validity.ok_or(Refusal::Malformed)?;
        if at < not_before || at > not_after {
            return Err(Refusal::Expired);
        }
    }
    let (not_before, not_after) = match root_valid {
        Some(dates) => dates,
        None => top.validity.ok_or(Refusal::Malformed)?,
    };
    if at < not_before || at > not_after {
        return Err(Refusal::Expired);
    }
    // 2. Revocation.
    if certs
        .iter()
        .any(|c| policy.revoked.contains(&c.serial_hex()))
    {
        return Err(Refusal::Revoked);
    }
    // 3. Only the leaf attests.
    if certs[1..].iter().any(|c| c.key_description.is_some()) {
        return Err(Refusal::NoAttestation);
    }
    Ok(root.into())
}

/// Checks the attestation's version, level and challenge (step 5, the start).
fn check_head(kd: &KeyDescription<'_>, challenge: &[u8]) -> Result<(), Refusal> {
    if kd.version < 3 {
        return Err(Refusal::TooOld);
    }
    if kd.attestation_level == Level::Software || kd.keymint_level == Level::Software {
        return Err(Refusal::Software);
    }
    if kd.challenge != challenge {
        return Err(Refusal::WrongChallenge);
    }
    Ok(())
}

/// Checks the locked, verified (or listed) OS and the app (step 5 end, 6).
fn check_platform(policy: &Policy, kd: &KeyDescription<'_>) -> Result<(bool, AppId), Refusal> {
    let bad = |_| Refusal::Malformed;
    let hw = &kd.hardware;
    let rot = hw
        .root_of_trust()
        .map_err(bad)?
        .ok_or(Refusal::UntrustedOs)?;
    let stock_os = match rot.state {
        BOOT_VERIFIED => true,
        BOOT_SELF_SIGNED if policy.os_keys.contains(&rot.boot_key) => false,
        _ => return Err(Refusal::UntrustedOs),
    };
    if !rot.locked {
        return Err(Refusal::UntrustedOs);
    }
    // The app (written by Android's keystore, outside the TEE: as
    // trustworthy as the verified OS above).
    let app = kd
        .software
        .application_id()
        .map_err(bad)?
        .or(hw.application_id().map_err(bad)?)
        .ok_or(Refusal::OtherApp)?;
    if policy.app.as_ref().is_some_and(|want| *want != app) {
        return Err(Refusal::OtherApp);
    }
    Ok((stock_os, app))
}

/// Does `proof` show that `key` lives in secure hardware, as `policy`
/// asks, at the time `now` (Unix seconds, from the caller's clock)? See
/// the crate docs for every check.
pub fn verify(
    policy: &Policy,
    key: &PublicKey,
    proof: &[u8],
    now: u64,
) -> Result<Verified, Refusal> {
    let ders = decode_android(proof)?;
    let certs = ders
        .iter()
        .map(|d| Cert::parse(d))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Refusal::Malformed)?;
    let root = check_chain(policy, &certs, now)?;
    // 3 (cont.). The leaf's attestation.
    let leaf = &certs[0];
    let ext = leaf.key_description.ok_or(Refusal::NoAttestation)?;
    // 4. The key.
    let (_, _, point) = spki_parts(leaf.spki).map_err(|_| Refusal::Malformed)?;
    match firl_crypto::parse_public_key(point) {
        Ok(k) if k == *key => {}
        _ => return Err(Refusal::OtherKey),
    }
    // 5. What the hardware says.
    let kd = KeyDescription::parse(ext).map_err(|_| Refusal::Malformed)?;
    let bad = |_| Refusal::Malformed;
    check_head(&kd, CHALLENGE)?;
    let hw = &kd.hardware;
    if hw.int(tag::ORIGIN).map_err(bad)? != Some(ORIGIN_GENERATED)
        || hw.int(tag::ALGORITHM).map_err(bad)? != Some(ALGORITHM_EC)
        || hw.int(tag::EC_CURVE).map_err(bad)? != Some(CURVE_P256)
        || !hw
            .int_set(tag::PURPOSE)
            .map_err(bad)?
            .contains(&PURPOSE_SIGN)
    {
        return Err(Refusal::WrongKind);
    }
    if hw.has(tag::NO_AUTH_REQUIRED) || !hw.has(tag::USER_AUTH_TYPE) {
        return Err(Refusal::NoUserAuth);
    }
    let (stock_os, app) = check_platform(policy, &kd)?;
    Ok(Verified {
        level: kd.keymint_level,
        root,
        stock_os,
        app,
    })
}

/// Does `proof` show that the RSA key `(n, e)` lives in secure hardware and
/// can only decrypt, with no padding, once the owner has unlocked for each
/// use (ADR 0069)? `challenge` is the attestation challenge the key was made
/// with. `n` is the big-endian modulus; `e` the public exponent.
///
/// Refused unless: the leaf's key is `(n, e)`; `e` is [`RSA_EXPONENT`] and
/// the modulus is [`RSA_BITS`] bits; the key is only for decryption, with no
/// padding; it has no validity window; the owner's unlock is needed for
/// each use (no unlock timeout, on any Android), and Android is 11 or later
/// ([`MIN_FRIEND_OS_VERSION`]). Dates are judged as
/// of the key's creation, as for identity keys.
pub fn verify_rsa_decrypt(
    policy: &Policy,
    n: &[u8],
    e: u64,
    challenge: &[u8],
    proof: &[u8],
    now: u64,
) -> Result<Verified, Refusal> {
    let ders = decode_android(proof)?;
    let certs = ders
        .iter()
        .map(|d| Cert::parse(d))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Refusal::Malformed)?;
    let root = check_chain(policy, &certs, now)?;
    let leaf = &certs[0];
    let ext = leaf.key_description.ok_or(Refusal::NoAttestation)?;
    // 4. The key: the leaf's modulus and exponent are the ones offered.
    let (alg, _, key) = spki_parts(leaf.spki).map_err(|_| Refusal::Malformed)?;
    if alg != cert::oid::RSA {
        return Err(Refusal::OtherKey);
    }
    let (leaf_n, leaf_e) = rsa_key_parts(key).map_err(|_| Refusal::Malformed)?;
    if strip_zeros(leaf_n) != strip_zeros(n) || leaf_e != e || e != RSA_EXPONENT {
        return Err(Refusal::OtherKey);
    }
    // 5. What the hardware says.
    let kd = KeyDescription::parse(ext).map_err(|_| Refusal::Malformed)?;
    let bad = |_| Refusal::Malformed;
    check_head(&kd, challenge)?;
    let hw = &kd.hardware;
    let purposes = hw.int_set(tag::PURPOSE).map_err(bad)?;
    let padding = hw.int_set(tag::PADDING).map_err(bad)?;
    if hw.int(tag::ORIGIN).map_err(bad)? != Some(ORIGIN_GENERATED)
        || hw.int(tag::ALGORITHM).map_err(bad)? != Some(ALGORITHM_RSA)
        || hw.int(tag::KEY_SIZE).map_err(bad)? != Some(RSA_BITS)
        || hw.int(tag::RSA_PUBLIC_EXPONENT).map_err(bad)? != Some(RSA_EXPONENT)
        || purposes != BTreeSet::from([PURPOSE_DECRYPT])
        || padding != BTreeSet::from([PADDING_NONE])
    {
        return Err(Refusal::WrongUse);
    }
    if hw.has(tag::ACTIVE_DATETIME)
        || hw.has(tag::ORIGINATION_EXPIRE_DATETIME)
        || hw.has(tag::USAGE_EXPIRE_DATETIME)
        || kd.software.has(tag::ACTIVE_DATETIME)
        || kd.software.has(tag::ORIGINATION_EXPIRE_DATETIME)
        || kd.software.has(tag::USAGE_EXPIRE_DATETIME)
    {
        return Err(Refusal::TimeWindow);
    }
    if hw.has(tag::NO_AUTH_REQUIRED)
        || !hw.has(tag::USER_AUTH_TYPE)
        || hw.has(tag::ALLOW_WHILE_ON_BODY)
    {
        return Err(Refusal::NoUserAuth);
    }
    // Every use needs the owner's unlock: a key with any unlock timeout is
    // refused, on every Android version (ADR 0069).
    if hw.int(tag::AUTH_TIMEOUT).map_err(bad)?.is_some() {
        return Err(Refusal::TimeWindow);
    }
    // Android 11 or later only (ADR 0069): an older phone can't be a
    // recovery friend, and a certificate with no version is refused too.
    let os = kd.software.int(tag::OS_VERSION).map_err(bad)?;
    if !os.is_some_and(|v| v >= MIN_FRIEND_OS_VERSION) {
        return Err(Refusal::OsTooOld);
    }
    let (stock_os, app) = check_platform(policy, &kd)?;
    Ok(Verified {
        level: kd.keymint_level,
        root,
        stock_os,
        app,
    })
}

/// The modulus and exponent of an RSA public key (PKCS#1 `RSAPublicKey`).
fn rsa_key_parts(key: &[u8]) -> Result<(&[u8], u64), der::Bad> {
    let seq = der::single(key, der::Tag::SEQUENCE)?;
    let mut r = seq.reader();
    let n = r.expect(der::Tag::INTEGER)?.value;
    let e = r.expect(der::Tag::INTEGER)?.small_uint()?;
    r.finish()?;
    Ok((n, e))
}

/// The bytes of a big-endian integer without leading zeros.
fn strip_zeros(b: &[u8]) -> &[u8] {
    let i = b.iter().position(|x| *x != 0).unwrap_or(b.len());
    &b[i..]
}

/// Checks a proof that a key lives in secure hardware. The meeting asks
/// one of these; [`AndroidKeyAttestation`] is today's only kind.
pub trait Verifier: Send + Sync {
    /// Does `proof` show that `key` lives in secure hardware, at `now`
    /// (Unix seconds)?
    fn verify(&self, key: &PublicKey, proof: &[u8], now: u64) -> Result<Verified, Refusal>;
}

/// [`Verifier`] for Android Key Attestation chains, under a [`Policy`].
#[derive(Clone, Debug)]
pub struct AndroidKeyAttestation(pub Policy);

impl Verifier for AndroidKeyAttestation {
    fn verify(&self, key: &PublicKey, proof: &[u8], now: u64) -> Result<Verified, Refusal> {
        verify(&self.0, key, proof, now)
    }
}

#[cfg(test)]
mod tests;
