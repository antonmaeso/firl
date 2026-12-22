//! X.509 certificates, read only as far as a chain check needs: the signed
//! bytes, names, serial, key, and one extension. The signature is checked
//! over the bytes exactly as received (never re-encoded).

use crate::der::{single, Bad, Tag, Tlv};

/// Object identifiers, as their encoded bytes.
pub(crate) mod oid {
    pub const EC_PUBLIC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
    pub const P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
    pub const P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];
    pub const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
    pub const RSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b];
    pub const RSA_SHA384: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0c];
    pub const RSA_SHA512: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0d];
    pub const ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
    pub const ECDSA_SHA384: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x03];
    pub const ECDSA_SHA512: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x04];
    /// Android Key Attestation's extension (KeyDescription).
    pub const KEY_DESCRIPTION: &[u8] =
        &[0x2b, 0x06, 0x01, 0x04, 0x01, 0xd6, 0x79, 0x02, 0x01, 0x11];
}

/// One certificate, borrowed from the bytes it was read from.
#[derive(Debug)]
pub(crate) struct Cert<'a> {
    /// The signed part, as received.
    pub tbs: &'a [u8],
    /// The signature algorithm's OID.
    pub sig_alg: &'a [u8],
    /// The signature's bytes.
    pub signature: &'a [u8],
    /// The serial number's bytes (big-endian, as encoded).
    pub serial: &'a [u8],
    /// Issuer and subject names, as encoded.
    pub issuer: &'a [u8],
    pub subject: &'a [u8],
    /// The SubjectPublicKeyInfo, as encoded.
    pub spki: &'a [u8],
    /// The KeyDescription extension's contents, if any.
    pub key_description: Option<&'a [u8]>,
    /// notBefore and notAfter, in Unix seconds. `None` when the dates
    /// can't be read: only a chain's CA certificates must have readable
    /// dates (the leaf's are not checked, see [`crate::verify`]).
    pub validity: Option<(i64, i64)>,
}

/// Reads a UTCTime (YYMMDDHHMMSSZ) or GeneralizedTime (YYYYMMDDHHMMSSZ)
/// as Unix seconds.
fn time(t: Tlv<'_>) -> Result<i64, Bad> {
    let s = t.value;
    let (year, rest) = if t.tag == Tag::UTC_TIME && s.len() == 13 {
        let yy = digits(&s[..2])?;
        (if yy < 50 { 2000 + yy } else { 1900 + yy }, &s[2..])
    } else if t.tag == Tag::GENERALIZED_TIME && s.len() == 15 {
        (digits(&s[..4])?, &s[4..])
    } else {
        return Err(Bad);
    };
    if rest.last() != Some(&b'Z') {
        return Err(Bad);
    }
    let month = digits(&rest[0..2])?;
    let day = digits(&rest[2..4])?;
    let (hour, min, sec) = (
        digits(&rest[4..6])?,
        digits(&rest[6..8])?,
        digits(&rest[8..10])?,
    );
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return Err(Bad);
    }
    let days = days_from_civil(year, month, day);
    Ok(days * 86_400 + hour * 3_600 + min * 60 + sec)
}

/// Decimal digits, all of them.
fn digits(b: &[u8]) -> Result<i64, Bad> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return Err(Bad);
    }
    Ok(b.iter().fold(0, |n, d| n * 10 + i64::from(d - b'0')))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's
/// algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// notBefore and notAfter of a Validity SEQUENCE.
fn read_validity(t: Tlv<'_>) -> Result<(i64, i64), Bad> {
    let mut r = t.reader();
    let not_before = time(r.next_tlv()?)?;
    let not_after = time(r.next_tlv()?)?;
    r.finish()?;
    Ok((not_before, not_after))
}

/// The algorithm OID (and its parameter, if an OID) of an
/// AlgorithmIdentifier.
fn algorithm(t: Tlv<'_>) -> Result<(&[u8], Option<&[u8]>), Bad> {
    let mut r = t.reader();
    let alg = r.expect(Tag::OID)?.value;
    let param = match r.optional(Tag::OID)? {
        Some(p) => Some(p.value),
        None => {
            // NULL or nothing.
            r.optional(Tag::NULL)?;
            None
        }
    };
    r.finish()?;
    Ok((alg, param))
}

impl<'a> Cert<'a> {
    /// Reads one DER certificate.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Bad> {
        let cert = single(bytes, Tag::SEQUENCE)?;
        let mut r = cert.reader();
        let tbs = r.expect(Tag::SEQUENCE)?;
        let (sig_alg, _) = algorithm(r.expect(Tag::SEQUENCE)?)?;
        let outer_alg = sig_alg;
        let signature = r.expect(Tag::BIT_STRING)?.bit_string()?;
        r.finish()?;

        let mut t = tbs.reader();
        t.optional(Tag::explicit(0))?;
        let serial = t.expect(Tag::INTEGER)?.value;
        let (inner_alg, _) = algorithm(t.expect(Tag::SEQUENCE)?)?;
        if inner_alg != outer_alg {
            return Err(Bad);
        }
        let issuer = t.expect(Tag::SEQUENCE)?.raw;
        let validity = read_validity(t.expect(Tag::SEQUENCE)?).ok();
        let subject = t.expect(Tag::SEQUENCE)?.raw;
        let spki = t.expect(Tag::SEQUENCE)?.raw;
        let mut key_description = None;
        while !t.is_empty() {
            let field = t.next_tlv()?;
            // [1], [2]: unique ids (ignored); [3]: extensions.
            if field.tag != Tag::explicit(3) {
                continue;
            }
            let exts = single(field.value, Tag::SEQUENCE)?;
            let mut e = exts.reader();
            while !e.is_empty() {
                let ext = e.expect(Tag::SEQUENCE)?;
                let mut x = ext.reader();
                let id = x.expect(Tag::OID)?.value;
                x.optional(Tag::BOOLEAN)?;
                let value = x.expect(Tag::OCTET_STRING)?.value;
                x.finish()?;
                if id == oid::KEY_DESCRIPTION {
                    if key_description.is_some() {
                        return Err(Bad);
                    }
                    key_description = Some(value);
                }
            }
        }
        Ok(Cert {
            tbs: tbs.raw,
            sig_alg,
            signature,
            serial,
            issuer,
            subject,
            spki,
            key_description,
            validity,
        })
    }

    /// Was this certificate signed by the key in `issuer_spki`?
    pub fn signed_by(&self, issuer_spki: &[u8]) -> bool {
        verify(issuer_spki, self.sig_alg, self.tbs, self.signature).is_ok()
    }

    /// The serial number in lower-case hex without leading zeros, as
    /// Google's revocation list writes it.
    pub fn serial_hex(&self) -> String {
        let hex: String = self.serial.iter().map(|b| format!("{b:02x}")).collect();
        let trimmed = hex.trim_start_matches('0');
        if trimmed.is_empty() {
            "0".into()
        } else {
            trimmed.into()
        }
    }
}

/// A SubjectPublicKeyInfo's parts: algorithm, curve (if an OID), key bytes.
pub(crate) type SpkiParts<'a> = (&'a [u8], Option<&'a [u8]>, &'a [u8]);

/// The parts of a SubjectPublicKeyInfo.
pub(crate) fn spki_parts(spki: &[u8]) -> Result<SpkiParts<'_>, Bad> {
    let s = single(spki, Tag::SEQUENCE)?;
    let mut r = s.reader();
    let (alg, param) = algorithm(r.expect(Tag::SEQUENCE)?)?;
    let key = r.expect(Tag::BIT_STRING)?.bit_string()?;
    r.finish()?;
    Ok((alg, param, key))
}

#[derive(Clone, Copy)]
enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

fn digest(hash: Hash, msg: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    match hash {
        Hash::Sha256 => sha2::Sha256::digest(msg).to_vec(),
        Hash::Sha384 => sha2::Sha384::digest(msg).to_vec(),
        Hash::Sha512 => sha2::Sha512::digest(msg).to_vec(),
    }
}

/// Checks `signature` (algorithm `sig_alg`) over `msg` with the key in
/// `spki`. ECDSA on P-256 and P-384, RSA PKCS#1 v1.5; SHA-256/384/512.
pub(crate) fn verify(spki: &[u8], sig_alg: &[u8], msg: &[u8], signature: &[u8]) -> Result<(), Bad> {
    use p256::ecdsa::signature::hazmat::PrehashVerifier;
    let (key_alg, curve, key) = spki_parts(spki)?;
    let (is_ec, hash) = match sig_alg {
        oid::ECDSA_SHA256 => (true, Hash::Sha256),
        oid::ECDSA_SHA384 => (true, Hash::Sha384),
        oid::ECDSA_SHA512 => (true, Hash::Sha512),
        oid::RSA_SHA256 => (false, Hash::Sha256),
        oid::RSA_SHA384 => (false, Hash::Sha384),
        oid::RSA_SHA512 => (false, Hash::Sha512),
        _ => return Err(Bad),
    };
    let prehash = digest(hash, msg);
    match (is_ec, key_alg, curve) {
        (true, oid::EC_PUBLIC_KEY, Some(oid::P256)) => {
            let vk = p256::ecdsa::VerifyingKey::from_sec1_bytes(key).map_err(|_| Bad)?;
            let sig = p256::ecdsa::Signature::from_der(signature).map_err(|_| Bad)?;
            vk.verify_prehash(&prehash, &sig).map_err(|_| Bad)
        }
        (true, oid::EC_PUBLIC_KEY, Some(oid::P384)) => {
            let vk = p384::ecdsa::VerifyingKey::from_sec1_bytes(key).map_err(|_| Bad)?;
            let sig = p384::ecdsa::Signature::from_der(signature).map_err(|_| Bad)?;
            vk.verify_prehash(&prehash, &sig).map_err(|_| Bad)
        }
        (false, oid::RSA, None) => {
            use rsa::pkcs8::DecodePublicKey;
            let pk = rsa::PublicKey::from_public_key_der(spki).map_err(|_| Bad)?;
            let sig = rsa::pkcs1v15::Signature::try_from(signature).map_err(|_| Bad)?;
            match hash {
                Hash::Sha256 => rsa::pkcs1v15::VerifyingKey::<sha2::Sha256>::new(pk)
                    .verify_prehash(&prehash, &sig),
                Hash::Sha384 => rsa::pkcs1v15::VerifyingKey::<sha2::Sha384>::new(pk)
                    .verify_prehash(&prehash, &sig),
                Hash::Sha512 => rsa::pkcs1v15::VerifyingKey::<sha2::Sha512>::new(pk)
                    .verify_prehash(&prehash, &sig),
            }
            .map_err(|_| Bad)
        }
        _ => Err(Bad),
    }
}
