//! The real `firl-wake-server` binary: it writes nothing, prints nothing
//! while serving, and a restart loses nothing (ADR 0046).

mod common;

use common::{http, post_wake, FakeService};
use firl_wake::{seal, PushAddress, ServerPublicKey};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_firl-wake-server");

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Every file under `dir`, with its size.
fn files(dir: &Path) -> Vec<(String, u64)> {
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let m = e.metadata().unwrap();
        if m.is_dir() {
            all.extend(files(&e.path()));
        } else {
            all.push((e.path().display().to_string(), m.len()));
        }
    }
    all.sort();
    all
}

struct Server {
    child: Child,
    port: u16,
}

impl Server {
    /// Starts the binary in `work` (its working, home and temp folder).
    async fn start(work: &Path, key: &Path) -> Server {
        let port = free_port();
        let mut child = Command::new(BIN)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", work)
            .env("TMPDIR", work)
            .env("FIRL_WAKE_KEY", key)
            .env("FIRL_WAKE_LISTEN", format!("127.0.0.1:{port}"))
            .env("FIRL_WAKE_ALLOW_LOCAL", "1")
            .current_dir(work)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let http = http();
        for _ in 0..200 {
            if http
                .get(format!("http://127.0.0.1:{port}/key"))
                .send()
                .await
                .is_ok()
            {
                return Server { child, port };
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let _ = child.kill();
        let out = child.wait_with_output().unwrap();
        panic!(
            "the server didn't start: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Stops it the hard way and returns everything it printed.
    fn kill(mut self) -> (Vec<u8>, Vec<u8>) {
        self.child.kill().unwrap();
        let out = self.child.wait_with_output().unwrap();
        (out.stdout, out.stderr)
    }

    fn addr(&self) -> std::net::SocketAddr {
        ([127, 0, 0, 1], self.port).into()
    }
}

#[tokio::test]
async fn the_server_writes_nothing_prints_nothing_and_a_restart_loses_nothing() {
    let work = tempfile::tempdir().unwrap();
    let keys = tempfile::tempdir().unwrap();
    let key = keys.path().join("wake.key");

    // keygen: a 0600 key file, and the public key on stdout.
    let out = Command::new(BIN)
        .args(["keygen", key.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let public = ServerPublicKey::from_hex(&String::from_utf8(out.stdout).unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&key).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let secret = std::fs::read_to_string(&key).unwrap();
    // It never overwrites a key.
    let again = Command::new(BIN)
        .args(["keygen", key.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!again.status.success());
    assert_eq!(std::fs::read_to_string(&key).unwrap(), secret);
    let shown = Command::new(BIN)
        .args(["public-key", key.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(shown.stdout).unwrap().trim(),
        public.to_hex()
    );

    let ntfy = FakeService::start().await;
    let endpoint = ntfy.url("/upSecretTopic?up=1");
    let token = seal(&PushAddress::UnifiedPush(endpoint.clone()), public).unwrap();
    let http = http();
    let keys_before = files(keys.path());

    let server = Server::start(work.path(), &key).await;
    assert_eq!(post_wake(&http, server.addr(), &token).await, 204);
    assert_eq!(post_wake(&http, server.addr(), b"garbage").await, 400);
    let (out1, err1) = server.kill();

    // A new process with nothing but the key file: the same token works.
    let server = Server::start(work.path(), &key).await;
    assert_eq!(post_wake(&http, server.addr(), &token).await, 204);
    let (out2, err2) = server.kill();

    assert_eq!(
        ntfy.got().len(),
        2,
        "both wake-ups reached the phone's distributor"
    );
    for printed in [out1, err1, out2, err2] {
        assert!(
            printed.is_empty(),
            "printed: {}",
            String::from_utf8_lossy(&printed)
        );
    }
    assert!(
        files(work.path()).is_empty(),
        "wrote {:?}",
        files(work.path())
    );
    assert_eq!(
        files(keys.path()),
        keys_before,
        "the key folder is unchanged"
    );
}

#[test]
fn a_wrong_setting_is_named_but_never_shown() {
    let out = Command::new(BIN)
        .env_clear()
        .env("FIRL_WAKE_KEY", "/nonexistent/very-secret-path")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("key file"), "{err}");
    assert!(!err.contains("very-secret-path"), "{err}");
}

#[test]
fn seal_makes_a_token_the_key_opens() {
    let key = firl_wake::ServerSecretKey::generate();
    let out = Command::new(BIN)
        .args([
            "seal",
            &key.public().to_hex(),
            "up",
            "https://ntfy.sh/upX?up=1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        firl_wake::open(&out.stdout, std::slice::from_ref(&key)).unwrap(),
        PushAddress::UnifiedPush("https://ntfy.sh/upX?up=1".into())
    );
    let bad = Command::new(BIN)
        .args(["seal", &key.public().to_hex(), "up", "ftp://x"])
        .output()
        .unwrap();
    assert!(!bad.status.success() && bad.stdout.is_empty());
}
