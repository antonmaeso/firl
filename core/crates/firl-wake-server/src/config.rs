//! Settings, from environment variables (read once at start; see
//! `docs/running.md`). Error messages name the setting, never its value.

use crate::limit::{Rule, Rules};
use crate::push::Reach;
use firl_wake::ServerSecretKey;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;

/// Where the server listens unless told otherwise.
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8470";

/// Everything the server needs to start.
pub struct Config {
    /// Address to listen on (`FIRL_WAKE_LISTEN`).
    pub listen: SocketAddr,
    /// The current key, then the ones being retired (`FIRL_WAKE_KEY`,
    /// `FIRL_WAKE_OLD_KEYS`: paths to key files).
    pub keys: Vec<ServerSecretKey>,
    /// A Firebase service-account file's content (`FIRL_WAKE_FCM_CREDENTIALS`:
    /// its path). Without it, FCM tokens are not supported.
    pub fcm_credentials: Option<String>,
    /// What UnifiedPush endpoints may be called (`FIRL_WAKE_ALLOW_LOCAL=1`,
    /// `FIRL_WAKE_UP_HOSTS=host,host`).
    pub reach: Reach,
    /// Trust `X-Forwarded-For` (`FIRL_WAKE_TRUST_PROXY=1`).
    pub trust_proxy: bool,
    /// The rate limit (`FIRL_WAKE_SENDER_BURST`, `FIRL_WAKE_SENDER_PER_SEC`,
    /// `FIRL_WAKE_RECIPIENT_BURST`, `FIRL_WAKE_RECIPIENT_EVERY_SECS`).
    pub rules: Rules,
}

/// Reads a key file: 64 hex digits.
pub fn read_key(path: &str) -> Result<ServerSecretKey, String> {
    let text = std::fs::read_to_string(PathBuf::from(path))
        .map_err(|e| format!("can't read a key file: {}", e.kind()))?;
    ServerSecretKey::from_hex(&text).map_err(|_| "a key file doesn't hold a key".to_owned())
}

fn number(env: &HashMap<String, String>, name: &str, default: f64) -> Result<f64, String> {
    match env.get(name) {
        None => Ok(default),
        Some(v) => match v.trim().parse::<f64>() {
            Ok(n) if n.is_finite() && n > 0.0 => Ok(n),
            _ => Err(format!("{name} must be a positive number")),
        },
    }
}

fn yes(env: &HashMap<String, String>, name: &str) -> bool {
    env.get(name).is_some_and(|v| v.trim() == "1")
}

impl Config {
    /// From the environment `env`.
    pub fn from_env(env: &HashMap<String, String>) -> Result<Config, String> {
        let listen = env
            .get("FIRL_WAKE_LISTEN")
            .map(String::as_str)
            .unwrap_or(DEFAULT_LISTEN)
            .parse()
            .map_err(|_| "FIRL_WAKE_LISTEN must be an address:port".to_owned())?;
        let key = env
            .get("FIRL_WAKE_KEY")
            .ok_or("FIRL_WAKE_KEY must name the key file (make one with `keygen`)")?;
        let mut keys = vec![read_key(key)?];
        if let Some(old) = env.get("FIRL_WAKE_OLD_KEYS") {
            for path in old.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                keys.push(read_key(path)?);
            }
        }
        let fcm_credentials = match env.get("FIRL_WAKE_FCM_CREDENTIALS") {
            Some(path) => Some(
                std::fs::read_to_string(path)
                    .map_err(|e| format!("can't read the FCM credentials: {}", e.kind()))?,
            ),
            None => None,
        };
        let hosts = env
            .get("FIRL_WAKE_UP_HOSTS")
            .map(|h| {
                h.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let d = Rules::default();
        let rules = Rules {
            sender: Rule {
                burst: number(env, "FIRL_WAKE_SENDER_BURST", d.sender.burst)?,
                per_sec: number(env, "FIRL_WAKE_SENDER_PER_SEC", d.sender.per_sec)?,
            },
            recipient: Rule {
                burst: number(env, "FIRL_WAKE_RECIPIENT_BURST", d.recipient.burst)?,
                per_sec: 1.0
                    / number(
                        env,
                        "FIRL_WAKE_RECIPIENT_EVERY_SECS",
                        1.0 / d.recipient.per_sec,
                    )?,
            },
            max_entries: d.max_entries,
        };
        Ok(Config {
            listen,
            keys,
            fcm_credentials,
            reach: Reach {
                allow_local: yes(env, "FIRL_WAKE_ALLOW_LOCAL"),
                hosts,
            },
            trust_proxy: yes(env, "FIRL_WAKE_TRUST_PROXY"),
            rules,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn settings_are_read_and_errors_never_show_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        let key = ServerSecretKey::generate();
        std::fs::write(&path, key.to_hex()).unwrap();
        let p = path.to_str().unwrap();
        let c = Config::from_env(&env(&[
            ("FIRL_WAKE_KEY", p),
            ("FIRL_WAKE_UP_HOSTS", "ntfy.sh, Push.Example"),
            ("FIRL_WAKE_RECIPIENT_EVERY_SECS", "30"),
        ]))
        .unwrap();
        assert_eq!(c.keys[0].public(), key.public());
        assert_eq!(c.reach.hosts, ["ntfy.sh", "push.example"]);
        assert!(!c.reach.allow_local && !c.trust_proxy);
        assert!((c.rules.recipient.per_sec - 1.0 / 30.0).abs() < 1e-9);
        assert_eq!(c.listen.to_string(), DEFAULT_LISTEN);

        assert!(Config::from_env(&env(&[])).is_err());
        let secret = "s3cret-value";
        for bad in [
            env(&[("FIRL_WAKE_KEY", p), ("FIRL_WAKE_LISTEN", secret)]),
            env(&[("FIRL_WAKE_KEY", p), ("FIRL_WAKE_SENDER_BURST", secret)]),
            env(&[("FIRL_WAKE_KEY", secret)]),
        ] {
            let e = Config::from_env(&bad).err().unwrap();
            assert!(!e.contains(secret), "{e}");
        }
        std::fs::write(&path, "my secret is not hex").unwrap();
        let e = Config::from_env(&env(&[("FIRL_WAKE_KEY", p)]))
            .err()
            .unwrap();
        assert!(!e.contains("secret"), "{e}");
    }
}
