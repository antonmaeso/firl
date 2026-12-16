//! A dev phone on a computer (fast track A.4): a software identity key, a
//! SQLCipher database and an iroh endpoint, all kept in one folder.
//!
//! **Dev only** (features `dev` + `host`): the identity key and the
//! database, pickle and endpoint keys sit in a plain file (`secrets`, mode
//! 0600) instead of secure hardware (K26). Never in a release build.

use crate::driver::{system_clock, Driver};
use crate::{Identity, LoadError, Node, NodeError};
use firl_net_iroh::IrohNet;
use firl_ports::SoftwareSigner;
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

struct Secrets {
    identity: [u8; 32],
    db: [u8; 32],
    pickle: [u8; 32],
    endpoint: [u8; 32],
}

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

#[cfg(unix)]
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

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), HostError> {
    std::fs::write(path, bytes).map_err(err)
}

/// Opens (or creates) the phone kept in `dir`, reachable through `relay`
/// and listening on `bind` if given. With `relay_only` it never connects
/// directly, so it needs a `relay` and no `bind`. Must run inside a tokio
/// runtime.
pub async fn open_dev_phone(
    dir: &Path,
    relay: Option<&str>,
    bind: Option<SocketAddr>,
    relay_only: bool,
) -> Result<Arc<Driver<IrohNet>>, HostError> {
    if relay_only && (relay.is_none() || bind.is_some()) {
        return Err(HostError(
            "relay-only needs a relay and can't listen on an address".into(),
        ));
    }
    std::fs::create_dir_all(dir).map_err(err)?;
    let secrets = read_or_make_secrets(&dir.join("secrets"))?;
    let signer =
        SoftwareSigner::from_secret(&secrets.identity).ok_or(HostError("bad key".into()))?;
    let identity = Identity::new(Arc::new(signer));
    let store = SqlCipherStore::open(&dir.join("firl.db"), &secrets.db).map_err(err)?;
    let now = (system_clock())();
    let mut node = match Node::open(identity.clone(), Box::new(store), secrets.pickle) {
        Ok(n) => n,
        Err(LoadError::Empty) => {
            let store = SqlCipherStore::open(&dir.join("firl.db"), &secrets.db).map_err(err)?;
            Node::create(identity, Box::new(store), secrets.pickle, now).map_err(err)?
        }
        Err(e) => return Err(err(e)),
    };
    let (net, slot) = match relay {
        Some(url) if relay_only => IrohNet::bind_relay_only(secrets.endpoint, url).await,
        _ => IrohNet::bind(secrets.endpoint, relay, bind).await,
    }
    .map_err(err)?;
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
