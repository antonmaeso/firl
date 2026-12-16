//! `firl-wake-server`: the stateless wake-up server (ADR 0046).
//!
//! ```text
//! firl-wake-server keygen <key file>     make a key (file 0600), print its public key
//! firl-wake-server public-key <key file> print a key file's public key
//! firl-wake-server seal <public key> up|fcm <address>
//!                                        a token for testing, raw to stdout
//! firl-wake-server [serve]               run, with the settings in the environment
//! ```
//!
//! While serving it prints nothing at all: only a setting that is wrong at
//! start is reported (by name, never by value).

use firl_wake::ServerSecretKey;
use firl_wake_server::config::{read_key, Config};
use firl_wake_server::fcm::Fcm;
use firl_wake_server::push::{client, PushSender, Senders, UnifiedPush};
use firl_wake_server::{serve, Wake};
use std::io::Write;
use std::sync::Arc;

fn keygen(path: &str) -> Result<(), String> {
    let key = ServerSecretKey::generate();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .map_err(|e| format!("can't create the key file: {}", e.kind()))?;
    file.write_all(format!("{}\n", key.to_hex()).as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("can't write the key file: {}", e.kind()))?;
    println!("{}", key.public().to_hex());
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["keygen", path] => return keygen(path),
        ["public-key", path] => {
            println!("{}", read_key(path)?.public().to_hex());
            return Ok(());
        }
        ["seal", public, kind, address] => {
            let key = firl_wake::ServerPublicKey::from_hex(public)
                .map_err(|_| "not a public key".to_owned())?;
            let address = match kind {
                "up" => firl_wake::PushAddress::UnifiedPush(address.into()),
                "fcm" => firl_wake::PushAddress::Fcm(address.into()),
                _ => return Err("the kind is `up` or `fcm`".into()),
            };
            let token =
                firl_wake::seal(&address, key).map_err(|_| "not a push address".to_owned())?;
            return std::io::stdout()
                .write_all(&token)
                .map_err(|e| format!("can't write: {}", e.kind()));
        }
        [] | ["serve"] => {}
        _ => {
            return Err(
                "usage: firl-wake-server [serve | keygen <file> | public-key <file> | seal <public key> up|fcm <address>]".into(),
            )
        }
    }
    let env = std::env::vars().collect();
    let config = Config::from_env(&env)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("can't start: {}", e.kind()))?;
    runtime.block_on(async move {
        let fcm = match &config.fcm_credentials {
            Some(json) => Some(Box::new(
                Fcm::new(client(&Default::default()), json).map_err(|e| e.to_string())?,
            ) as Box<dyn PushSender>),
            None => None,
        };
        let senders = Senders {
            unified_push: Some(Box::new(UnifiedPush::new(config.reach.clone()))),
            fcm,
        };
        let wake = Wake::new(config.keys, Box::new(senders), config.rules)
            .trusting_proxy(config.trust_proxy);
        let listener = tokio::net::TcpListener::bind(config.listen)
            .await
            .map_err(|e| format!("can't listen on FIRL_WAKE_LISTEN: {}", e.kind()))?;
        tokio::select! {
            _ = serve(listener, Arc::new(wake)) => {}
            _ = tokio::signal::ctrl_c() => {}
        }
        Ok(())
    })
}

fn main() {
    // A panic message could hold a request's data: print nothing, ever.
    std::panic::set_hook(Box::new(|_| {}));
    if let Err(e) = run() {
        eprintln!("firl-wake-server: {e}");
        std::process::exit(2);
    }
}
