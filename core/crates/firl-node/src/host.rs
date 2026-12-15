//! A phone that keeps its data in a folder: a SQLCipher database and an
//! iroh endpoint, with one of two kinds of keys.
//!
//! - [`open_phone`] (every build, ADR 0060): the identity key lives in the
//!   phone's secure hardware, reached through a [`DeviceSigner`] the app
//!   gives, with its key attestation; the database, pickle and endpoint
//!   keys come from one storage key the app keeps wrapped by a hardware key.
//!   Builds without `dev` refuse to open unless the identity key's own
//!   attestation passes ([`firl_attest`]), and then ask the same of everyone
//!   met.
//! - `open_dev_phone` (**dev only**, features `dev` + `host`, fast track
//!   A.4): a software identity key; it and the database, pickle and
//!   endpoint keys sit in a plain file (`secrets`, mode 0600). Never in a
//!   release build.

use crate::driver::{system_clock, Driver};
use crate::{Identity, LoadError, Node, NodeError};
use firl_attest::Policy;
pub use firl_attest::{Level, Refusal, Verified};
use firl_net_iroh::IrohNet;
#[cfg(feature = "dev")]
use firl_ports::SoftwareSigner;
pub use firl_ports::{DeviceSigner, SignError};
use firl_store_sqlcipher::SqlCipherStore;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

/// Why the phone couldn't start.
#[derive(Debug)]
pub struct HostError(pub String);

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HostError {}

fn err(e: impl std::fmt::Display) -> HostError {
    HostError(e.to_string())
}

#[cfg(feature = "dev")]
struct Secrets {
    identity: [u8; 32],
    db: [u8; 32],
    pickle: [u8; 32],
    endpoint: [u8; 32],
}

#[cfg(feature = "dev")]
fn read_or_make_secrets(path: &Path) -> Result<Secrets, HostError> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let identity = loop {
                let s: [u8; 32] = crate::identity::random_bytes();
                if SoftwareSigner::from_secret(&s).is_some() {
                    break s;
                }
            };
            let mut b = identity.to_vec();
            b.extend(crate::identity::random_bytes::<32>());
            b.extend(Node::new_pickle_key());
            b.extend(IrohNet::new_secret());
            write_private(path, &b)?;
            b
        }
        Err(e) => return Err(err(e)),
    };
    if bytes.len() != 128 {
        return Err(HostError(format!("{} is damaged", path.display())));
    }
    let part = |i: usize| -> [u8; 32] { bytes[i * 32..(i + 1) * 32].try_into().expect("32") };
    Ok(Secrets {
        identity: part(0),
        db: part(1),
        pickle: part(2),
        endpoint: part(3),
    })
}

#[cfg(all(unix, feature = "dev"))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), HostError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(err)?;
    f.write_all(bytes).map_err(err)
}

#[cfg(all(not(unix), feature = "dev"))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), HostError> {
    std::fs::write(path, bytes).map_err(err)
}

/// The keys a phone's data is opened with.
struct Keys {
    db: [u8; 32],
    pickle: [u8; 32],
    endpoint: [u8; 32],
}

impl Keys {
    /// The database, pickle and endpoint keys made from one storage key,
    /// each under its own label (BLAKE3).
    fn from_storage_key(storage: &[u8; 32]) -> Keys {
        let part = |label: &[u8]| firl_crypto::hash(&[label, storage]);
        Keys {
            db: part(b"firl/storage/db/1"),
            pickle: part(b"firl/storage/pickle/1"),
            endpoint: part(b"firl/storage/endpoint/1"),
        }
    }
}

/// Signs with a key the app holds (Android Keystore), given as its SEC1
/// public key and a function returning DER ECDSA signatures over SHA-256
/// (`SHA256withECDSA`). Turns them into the core's raw low-S form (ADR
/// 0019) and checks each one before handing it on, so a keystore that
/// answers wrongly fails here, not at another phone.
pub struct HardwareSigner {
    key: firl_types::PublicKey,
    sign_der: Box<SignDer>,
}

/// The app's signing function: DER signature, or why it couldn't sign.
pub type SignDer = dyn Fn(&[u8]) -> Result<Vec<u8>, SignError> + Send + Sync;

impl HardwareSigner {
    /// `public_key`: SEC1 (compressed or uncompressed) P-256.
    pub fn new(
        public_key: &[u8],
        sign_der: impl Fn(&[u8]) -> Result<Vec<u8>, SignError> + Send + Sync + 'static,
    ) -> Result<HardwareSigner, HostError> {
        let key = firl_crypto::parse_public_key(public_key)
            .map_err(|_| HostError("the hardware key isn't a P-256 key".into()))?;
        Ok(HardwareSigner {
            key,
            sign_der: Box::new(sign_der),
        })
    }
}

impl DeviceSigner for HardwareSigner {
    fn public_key(&self) -> firl_types::PublicKey {
        self.key
    }

    fn sign(&self, msg: &[u8]) -> Result<firl_types::Signature, SignError> {
        let der = (self.sign_der)(msg)?;
        let sig = firl_crypto::signature_from_der(&der).map_err(|_| SignError::Unavailable)?;
        firl_crypto::verify(&self.key, msg, &sig).map_err(|_| SignError::Unavailable)?;
        Ok(sig)
    }
}

/// What the app hands in for a phone whose identity key is in secure
/// hardware (ADR 0060).
pub struct HardwareKeys {
    /// The identity key (Android Keystore through the FFI).
    pub signer: Arc<dyn DeviceSigner>,
    /// The key's attestation certificate chain, leaf first (DER).
    pub chain: Vec<Vec<u8>>,
    /// 32 random bytes the app keeps wrapped by a hardware key: the
    /// database, pickle and endpoint keys are made from them.
    pub storage_key: [u8; 32],
}

/// How this phone's own key fared under the release policy: what its
/// attestation showed, or why it was refused.
pub type KeyCheck = Result<Verified, Refusal>;

/// Checks this phone's own key: Google's roots, any app (the app asking is
/// this one).
pub fn check_own_key(signer: &dyn DeviceSigner, chain: &[Vec<u8>]) -> KeyCheck {
    let proof = firl_attest::encode_android(chain).unwrap_or_default();
    firl_attest::verify(&Policy::google(), &signer.public_key(), &proof)
}

/// Opens (or creates) the phone kept in `dir` with a hardware identity
/// key, reachable through `relay` (see [`open_dev_phone`] for `relay` and
/// `relay_only`). Must run inside a tokio runtime.
///
/// Builds without `dev` refuse a key whose attestation doesn't pass (a
/// software key, an unlocked bootloader, …) and then require every phone
/// met to show a key made the same way by the same app (the package and
/// signing certificates this phone's own attestation names). Dev builds
/// open with any key and meet without attestation; the [`KeyCheck`] says
/// how the key would have fared.
pub async fn open_phone(
    dir: &Path,
    keys: HardwareKeys,
    relay: Option<&str>,
    relay_only: bool,
) -> Result<(Arc<Driver<IrohNet>>, KeyCheck), HostError> {
    let own = check_own_key(keys.signer.as_ref(), &keys.chain);
    let check = release_check(&own)?;
    let proof = firl_attest::encode_android(&keys.chain).unwrap_or_default();
    let identity = Identity::attested(keys.signer, proof);
    let storage = Keys::from_storage_key(&keys.storage_key);
    let driver = open_with(dir, identity, storage, relay, None, relay_only, check).await?;
    Ok((driver, own))
}

/// The meeting check a build without `dev` uses, or why it can't open.
#[cfg(not(feature = "dev"))]
fn release_check(own: &KeyCheck) -> Result<Option<firl_meet::Attestation>, HostError> {
    match own {
        Ok(v) => {
            let policy = Policy::google().for_app(v.app.clone());
            Ok(Some(firl_meet::Attestation::with(move |key, proof| {
                firl_attest::verify(&policy, key, proof).is_ok()
            })))
        }
        Err(why) => Err(HostError(format!(
            "this phone's key isn't protected well enough: {why}"
        ))),
    }
}

/// Dev builds: any key opens, and meetings go without attestation.
#[cfg(feature = "dev")]
fn release_check(_own: &KeyCheck) -> Result<Option<firl_meet::Attestation>, HostError> {
    Ok(None)
}

/// Opens (or creates) the phone kept in `dir`, reachable through `relay`
/// and listening on `bind` if given. With `relay_only` it never connects
/// directly, so it needs a `relay` and no `bind`. Must run inside a tokio
/// runtime. **Dev only:** software keys in a plain file.
#[cfg(feature = "dev")]
pub async fn open_dev_phone(
    dir: &Path,
    relay: Option<&str>,
    bind: Option<SocketAddr>,
    relay_only: bool,
) -> Result<Arc<Driver<IrohNet>>, HostError> {
    check_relay(relay, bind, relay_only)?;
    std::fs::create_dir_all(dir).map_err(err)?;
    let secrets = read_or_make_secrets(&dir.join("secrets"))?;
    let signer =
        SoftwareSigner::from_secret(&secrets.identity).ok_or(HostError("bad key".into()))?;
    let identity = Identity::new(Arc::new(signer));
    let keys = Keys {
        db: secrets.db,
        pickle: secrets.pickle,
        endpoint: secrets.endpoint,
    };
    open_with(dir, identity, keys, relay, bind, relay_only, None).await
}

fn check_relay(
    relay: Option<&str>,
    bind: Option<SocketAddr>,
    relay_only: bool,
) -> Result<(), HostError> {
    if relay_only && (relay.is_none() || bind.is_some()) {
        return Err(HostError(
            "relay-only needs a relay and can't listen on an address".into(),
        ));
    }
    Ok(())
}

async fn bind_net(
    secret: [u8; 32],
    relay: Option<&str>,
    bind: Option<SocketAddr>,
    relay_only: bool,
) -> Result<(IrohNet, firl_net_iroh::InboundSlot), HostError> {
    match relay {
        #[cfg(feature = "dev")]
        Some(url) if relay_only => IrohNet::bind_relay_only(secret, url).await,
        #[cfg(not(feature = "dev"))]
        Some(_) if relay_only => return Err(HostError("relay-only is for dev builds".into())),
        _ => IrohNet::bind(secret, relay, bind).await,
    }
    .map_err(err)
}

async fn open_with(
    dir: &Path,
    identity: Identity,
    keys: Keys,
    relay: Option<&str>,
    bind: Option<SocketAddr>,
    relay_only: bool,
    check: Option<firl_meet::Attestation>,
) -> Result<Arc<Driver<IrohNet>>, HostError> {
    check_relay(relay, bind, relay_only)?;
    std::fs::create_dir_all(dir).map_err(err)?;
    let store = SqlCipherStore::open(&dir.join("firl.db"), &keys.db).map_err(err)?;
    let now = (system_clock())();
    let mut node = match Node::open(identity.clone(), Box::new(store), keys.pickle) {
        Ok(n) => n,
        Err(LoadError::Empty) => {
            let store = SqlCipherStore::open(&dir.join("firl.db"), &keys.db).map_err(err)?;
            Node::create(identity, Box::new(store), keys.pickle, now).map_err(err)?
        }
        Err(e) => return Err(err(e)),
    };
    if let Some(check) = check {
        node.set_attestation(check);
    }
    let (net, slot) = bind_net(keys.endpoint, relay, bind, relay_only).await?;
    let wanted = (net.endpoint_id(), relay.map(String::from));
    let have = node.endpoint().map(|e| (e.endpoint, e.relay.clone()));
    if have.as_ref() != Some(&wanted) {
        node.set_endpoint(wanted.0, wanted.1, now)
            .map_err(|e: NodeError| err(e))?;
    }
    let driver = Arc::new(Driver::new(node, net, system_clock()));
    slot.set(driver.clone());
    Ok(driver)
}

/// The directory a dev phone uses to find recovered contacts and to be
/// found after a recovery (ADR 0047): the public Mainline DHT, joined
/// through `bootstrap` nodes if given (e.g. one on the user's own relay
/// machine), else through Mainline's usual ones.
pub fn dht_directory(
    bootstrap: Option<&[String]>,
) -> Result<Arc<dyn firl_ports::Directory>, HostError> {
    let d = match bootstrap {
        Some(b) => firl_net_iroh::MainlineDirectory::with_bootstrap(b),
        None => firl_net_iroh::MainlineDirectory::public(),
    }
    .map_err(err)?;
    Ok(Arc::new(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use firl_ports::SoftwareSigner;

    #[test]
    fn the_storage_key_makes_three_different_keys() {
        let a = Keys::from_storage_key(&[1; 32]);
        let b = Keys::from_storage_key(&[2; 32]);
        assert!(a.db != a.pickle && a.pickle != a.endpoint && a.db != a.endpoint);
        assert!(a.db != b.db && a.pickle != b.pickle && a.endpoint != b.endpoint);
        assert_eq!(a.db, Keys::from_storage_key(&[1; 32]).db);
    }

    /// DER signatures, high S included, become the core's form; wrong
    /// ones and keystore errors become `SignError`s.
    #[test]
    fn a_hardware_signer_takes_der_and_checks_it() {
        let soft = SoftwareSigner::generate();
        let key = soft.public_key();
        let soft = Arc::new(soft);
        let s2 = soft.clone();
        let hw = HardwareSigner::new(key.as_bytes(), move |m| {
            // A DER signature with high S, as Android may give.
            let raw = s2.sign(m).unwrap();
            Ok(high_s_der(&raw.0))
        })
        .unwrap();
        assert_eq!(hw.public_key(), key);
        let sig = hw.sign(b"hello").unwrap();
        firl_crypto::verify(&key, b"hello", &sig).unwrap();
        // A signature by another key is refused.
        let other = Arc::new(SoftwareSigner::generate());
        let wrong = HardwareSigner::new(key.as_bytes(), move |m| {
            Ok(high_s_der(&other.sign(m).unwrap().0))
        })
        .unwrap();
        assert_eq!(wrong.sign(b"hello"), Err(SignError::Unavailable));
        let garbage = HardwareSigner::new(key.as_bytes(), |_| Ok(vec![1, 2, 3])).unwrap();
        assert_eq!(garbage.sign(b"x"), Err(SignError::Unavailable));
        let locked = HardwareSigner::new(key.as_bytes(), |_| Err(SignError::NeedsAuth)).unwrap();
        assert_eq!(locked.sign(b"x"), Err(SignError::NeedsAuth));
        assert!(HardwareSigner::new(&[4; 65], |_| Ok(Vec::new())).is_err());
    }

    /// `raw` (r ‖ s, low S) as DER with s replaced by n − s.
    fn high_s_der(raw: &[u8; 64]) -> Vec<u8> {
        const N: [u8; 32] = [
            0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
            0xff, 0xff, 0xbc, 0xe6, 0xfa, 0xad, 0xa7, 0x17, 0x9e, 0x84, 0xf3, 0xb9, 0xca, 0xc2,
            0xfc, 0x63, 0x25, 0x51,
        ];
        let mut s = [0u8; 32];
        let mut borrow = 0i16;
        for i in (0..32).rev() {
            let d = i16::from(N[i]) - i16::from(raw[32 + i]) - borrow;
            borrow = i16::from(d < 0);
            s[i] = (d + 256 * borrow) as u8;
        }
        let int = |v: &[u8]| {
            let mut v: Vec<u8> = v.iter().copied().skip_while(|b| *b == 0).collect();
            if v.first().is_none_or(|b| b & 0x80 != 0) {
                v.insert(0, 0);
            }
            let mut out = vec![2, v.len() as u8];
            out.extend(v);
            out
        };
        let body = [int(&raw[..32]), int(&s)].concat();
        let mut out = vec![0x30, body.len() as u8];
        out.extend(body);
        out
    }

    fn keys(signer: &Arc<SoftwareSigner>, storage_key: [u8; 32]) -> HardwareKeys {
        HardwareKeys {
            signer: signer.clone(),
            chain: Vec::new(),
            storage_key,
        }
    }

    /// Dev builds open with a software key (emulators) and say how the
    /// key would fare in a release build; the same storage key opens the
    /// same phone again, another one can't.
    #[cfg(feature = "dev")]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dev_build_opens_a_phone_with_a_key_without_attestation() {
        let dir = tempfile::tempdir().unwrap();
        let signer = Arc::new(SoftwareSigner::generate());
        let (driver, check) = open_phone(dir.path(), keys(&signer, [7; 32]), None, false)
            .await
            .unwrap();
        assert_eq!(check, Err(Refusal::Missing));
        let me = driver.node().id();
        assert_eq!(me, signer.public_key());
        drop(driver);
        let (again, _) = open_phone(dir.path(), keys(&signer, [7; 32]), None, false)
            .await
            .unwrap();
        assert_eq!(again.node().id(), me);
        drop(again);
        assert!(open_phone(dir.path(), keys(&signer, [8; 32]), None, false)
            .await
            .is_err());
    }

    /// 🔒 A build without `dev` refuses a key whose attestation doesn't
    /// pass (here: a software key with none), before touching any file.
    #[cfg(not(feature = "dev"))]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_release_build_refuses_a_key_without_attestation() {
        let dir = tempfile::tempdir().unwrap();
        let signer = Arc::new(SoftwareSigner::generate());
        let refused = open_phone(dir.path(), keys(&signer, [7; 32]), None, false).await;
        let Err(e) = refused else {
            panic!("a software key must not open a release phone")
        };
        assert!(e.0.contains("no attestation"), "{e}");
        assert!(!dir.path().join("firl.db").exists());
    }
}
