//! Android's attestation extension (`KeyDescription`, OID
//! 1.3.6.1.4.1.11129.2.1.17), read only as far as [`crate::verify`] needs.
//! Schema: <https://source.android.com/docs/security/features/keystore/attestation>.

use crate::der::{single, Bad, Reader, Tag, Tlv};
use std::collections::{BTreeMap, BTreeSet};

/// Where a key lives, as the attestation says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// In ordinary memory: copyable. Never accepted.
    Software,
    /// In the phone's Trusted Execution Environment.
    TrustedEnvironment,
    /// In a separate secure chip (StrongBox).
    StrongBox,
}

impl Level {
    fn from(n: u64) -> Result<Level, Bad> {
        match n {
            0 => Ok(Level::Software),
            1 => Ok(Level::TrustedEnvironment),
            2 => Ok(Level::StrongBox),
            _ => Err(Bad),
        }
    }
}

/// What the attestation says about the operating system's boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RootOfTrust {
    pub boot_key: Vec<u8>,
    pub locked: bool,
    /// 0 Verified (the phone maker's OS), 1 SelfSigned (another OS with its
    /// own key, e.g. GrapheneOS), 2 Unverified, 3 Failed.
    pub state: u64,
}

/// Which app made the key: package names and signing certificate digests
/// (SHA-256). Versions are left out: two phones may run different ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct AppId {
    /// Package names (one, unless the app shares its user id).
    pub packages: BTreeSet<Vec<u8>>,
    /// SHA-256 digests of the app's signing certificates.
    pub signatures: BTreeSet<Vec<u8>>,
}

/// The fields of an authorization list that are checked.
#[derive(Debug, Default)]
pub(crate) struct Auths<'a> {
    fields: BTreeMap<u32, Tlv<'a>>,
}

/// Authorization tags (KeyMint `Tag` numbers).
pub(crate) mod tag {
    pub const PURPOSE: u32 = 1;
    pub const ALGORITHM: u32 = 2;
    pub const KEY_SIZE: u32 = 3;
    pub const PADDING: u32 = 5;
    pub const EC_CURVE: u32 = 10;
    pub const RSA_PUBLIC_EXPONENT: u32 = 200;
    pub const ACTIVE_DATETIME: u32 = 400;
    pub const ORIGINATION_EXPIRE_DATETIME: u32 = 401;
    pub const USAGE_EXPIRE_DATETIME: u32 = 402;
    pub const NO_AUTH_REQUIRED: u32 = 503;
    pub const USER_AUTH_TYPE: u32 = 504;
    pub const AUTH_TIMEOUT: u32 = 505;
    pub const ALLOW_WHILE_ON_BODY: u32 = 506;
    pub const OS_VERSION: u32 = 705;
    pub const ORIGIN: u32 = 702;
    pub const ROOT_OF_TRUST: u32 = 704;
    pub const APPLICATION_ID: u32 = 709;
    /// When the key was made, in milliseconds since 1970 (software list).
    pub const CREATION_DATETIME: u32 = 701;
}

impl<'a> Auths<'a> {
    fn parse(t: Tlv<'a>) -> Result<Self, Bad> {
        let mut fields = BTreeMap::new();
        let mut r = t.reader();
        while !r.is_empty() {
            let f = r.next_tlv()?;
            if f.tag.class != crate::der::CONTEXT || !f.tag.constructed {
                return Err(Bad);
            }
            if fields.insert(f.tag.number, f).is_some() {
                return Err(Bad);
            }
        }
        Ok(Auths { fields })
    }

    fn inner(&self, tag: u32) -> Result<Option<Tlv<'a>>, Bad> {
        match self.fields.get(&tag) {
            None => Ok(None),
            Some(f) => {
                let mut r = Reader::new(f.value);
                let t = r.next_tlv()?;
                r.finish()?;
                Ok(Some(t))
            }
        }
    }

    /// Is `tag` present?
    pub fn has(&self, tag: u32) -> bool {
        self.fields.contains_key(&tag)
    }

    /// An INTEGER field.
    pub fn int(&self, tag: u32) -> Result<Option<u64>, Bad> {
        match self.inner(tag)? {
            None => Ok(None),
            Some(t) if t.tag == Tag::INTEGER => t.small_uint().map(Some),
            Some(_) => Err(Bad),
        }
    }

    /// A SET OF INTEGER field.
    pub fn int_set(&self, tag: u32) -> Result<BTreeSet<u64>, Bad> {
        let mut out = BTreeSet::new();
        if let Some(t) = self.inner(tag)? {
            if t.tag != Tag::SET {
                return Err(Bad);
            }
            let mut r = t.reader();
            while !r.is_empty() {
                out.insert(r.expect(Tag::INTEGER)?.small_uint()?);
            }
        }
        Ok(out)
    }

    pub fn root_of_trust(&self) -> Result<Option<RootOfTrust>, Bad> {
        let Some(t) = self.inner(tag::ROOT_OF_TRUST)? else {
            return Ok(None);
        };
        if t.tag != Tag::SEQUENCE {
            return Err(Bad);
        }
        let mut r = t.reader();
        let boot_key = r.expect(Tag::OCTET_STRING)?.value.to_vec();
        let locked = r.expect(Tag::BOOLEAN)?.boolean()?;
        let state = r.expect(Tag::ENUMERATED)?.small_uint()?;
        // verifiedBootHash (version 3 and later) is not checked.
        Ok(Some(RootOfTrust {
            boot_key,
            locked,
            state,
        }))
    }

    pub fn application_id(&self) -> Result<Option<AppId>, Bad> {
        let Some(t) = self.inner(tag::APPLICATION_ID)? else {
            return Ok(None);
        };
        if t.tag != Tag::OCTET_STRING {
            return Err(Bad);
        }
        let seq = single(t.value, Tag::SEQUENCE)?;
        let mut r = seq.reader();
        let mut id = AppId::default();
        let mut infos = r.expect(Tag::SET)?.reader();
        while !infos.is_empty() {
            let mut info = infos.expect(Tag::SEQUENCE)?.reader();
            id.packages
                .insert(info.expect(Tag::OCTET_STRING)?.value.to_vec());
            info.expect(Tag::INTEGER)?;
            info.finish()?;
        }
        let mut digests = r.expect(Tag::SET)?.reader();
        while !digests.is_empty() {
            id.signatures
                .insert(digests.expect(Tag::OCTET_STRING)?.value.to_vec());
        }
        r.finish()?;
        Ok(Some(id))
    }
}

/// The parts of a `KeyDescription` that are checked.
#[derive(Debug)]
pub(crate) struct KeyDescription<'a> {
    pub version: u64,
    pub attestation_level: Level,
    pub keymint_level: Level,
    pub challenge: &'a [u8],
    pub software: Auths<'a>,
    pub hardware: Auths<'a>,
}

impl<'a> KeyDescription<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Bad> {
        let seq = single(bytes, Tag::SEQUENCE)?;
        let mut r = seq.reader();
        let version = r.expect(Tag::INTEGER)?.small_uint()?;
        let attestation_level = Level::from(r.expect(Tag::ENUMERATED)?.small_uint()?)?;
        r.expect(Tag::INTEGER)?;
        let keymint_level = Level::from(r.expect(Tag::ENUMERATED)?.small_uint()?)?;
        let challenge = r.expect(Tag::OCTET_STRING)?.value;
        r.expect(Tag::OCTET_STRING)?; // uniqueId: not asked for, not used
        let software = Auths::parse(r.expect(Tag::SEQUENCE)?)?;
        let hardware = Auths::parse(r.expect(Tag::SEQUENCE)?)?;
        // Fields a later version may add after these are not read.
        Ok(KeyDescription {
            version,
            attestation_level,
            keymint_level,
            challenge,
            software,
            hardware,
        })
    }
}
