//! Sending the content-free push: UnifiedPush (an HTTP POST to the
//! phone's endpoint, RFC 8030 style) and Firebase Cloud Messaging (HTTP
//! v1). Behind [`PushSender`], so tests use fakes.
//!
//! Nothing here prints or logs: not the address, not the credentials, not
//! the push service's answer.

use firl_wake::PushAddress;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// A boxed future (the senders are trait objects).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// How long one push may take.
const PUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a push wasn't sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushError {
    /// The push service says this address no longer exists: the phone has
    /// a new one, and the sender should drop the token.
    Gone,
    /// This server doesn't send this kind of push (e.g. FCM isn't set up),
    /// or refuses the address (not https, a private network, a host not
    /// on its list).
    NotSupported,
    /// The push service failed or didn't answer in time; try later.
    Failed,
}

/// Sends a content-free wake-up push to one address.
pub trait PushSender: Send + Sync {
    /// Sends it. Must not keep `to` anywhere.
    fn send<'a>(&'a self, to: &'a PushAddress) -> BoxFuture<'a, Result<(), PushError>>;
}

impl<S: PushSender + ?Sized> PushSender for Arc<S> {
    fn send<'a>(&'a self, to: &'a PushAddress) -> BoxFuture<'a, Result<(), PushError>> {
        (**self).send(to)
    }
}

/// What the server may reach.
#[derive(Debug, Clone, Default)]
pub struct Reach {
    /// Allow `http://` endpoints and addresses on private, loopback and
    /// link-local networks. Only for a test network (devnet's ntfy).
    pub allow_local: bool,
    /// If not empty, the only UnifiedPush hosts allowed.
    pub hosts: Vec<String>,
}

/// Is `ip` somewhere on the public internet? Anyone can seal any URL to
/// the server's public key, so without this check the server could be
/// made to call into its own network (SSRF).
pub fn is_public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_private()
                || a.is_loopback()
                || a.is_link_local()
                || a.is_unspecified()
                || a.is_broadcast()
                || a.is_documentation()
                || a.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // carrier NAT
                || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
                || o[0] >= 240)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            !(a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link local
                || (s[0] == 0x2001 && s[1] == 0xdb8)) // documentation
        }
    }
}

/// Resolves names and keeps only public addresses (unless local ones are
/// allowed), so a name can't point the server into its own network.
struct PublicOnly {
    allow_local: bool,
}

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        let allow_local = self.allow_local;
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| allow_local || is_public(a.ip()))
                .collect();
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// The HTTP client every sender uses: TLS with the Mozilla roots, no
/// redirects (a redirect could point anywhere), no proxy from the
/// environment, short timeouts, and the resolver above.
pub fn client(reach: &Reach) -> reqwest::Client {
    // ring, as iroh uses: rustls marks it deprecated for lacking
    // post-quantum key exchange. What crosses these connections is a push
    // address the push service knows anyway, and an empty message.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(PUSH_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .dns_resolver(Arc::new(PublicOnly {
            allow_local: reach.allow_local,
        }))
        .build()
        .expect("the HTTP client's settings are fixed")
}

/// UnifiedPush: an empty POST to the phone's endpoint (RFC 8030). The
/// endpoint belongs to the phone's own distributor (ntfy or another), so
/// no Google or Apple service is involved.
pub struct UnifiedPush {
    http: reqwest::Client,
    reach: Reach,
}

impl UnifiedPush {
    /// A sender with the given reach.
    pub fn new(reach: Reach) -> Self {
        UnifiedPush {
            http: client(&reach),
            reach,
        }
    }

    /// The endpoint as a URL, if this server may call it.
    fn allowed(&self, endpoint: &str) -> Option<reqwest::Url> {
        let url = reqwest::Url::parse(endpoint).ok()?;
        let scheme_ok = match url.scheme() {
            "https" => true,
            "http" => self.reach.allow_local,
            _ => false,
        };
        if !scheme_ok || !url.username().is_empty() || url.password().is_some() {
            return None;
        }
        let host = url.host()?;
        // An address written out bypasses the resolver: check it here.
        let literal = match host {
            url::Host::Ipv4(a) => Some(IpAddr::V4(a)),
            url::Host::Ipv6(a) => Some(IpAddr::V6(a)),
            url::Host::Domain(_) => None,
        };
        if let Some(ip) = literal {
            if !self.reach.allow_local && !is_public(ip) {
                return None;
            }
        }
        if !self.reach.hosts.is_empty() {
            let name = url.host_str()?.to_ascii_lowercase();
            if !self
                .reach
                .hosts
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&name))
            {
                return None;
            }
        }
        Some(url)
    }
}

impl PushSender for UnifiedPush {
    fn send<'a>(&'a self, to: &'a PushAddress) -> BoxFuture<'a, Result<(), PushError>> {
        Box::pin(async move {
            let PushAddress::UnifiedPush(endpoint) = to else {
                return Err(PushError::NotSupported);
            };
            let url = self.allowed(endpoint).ok_or(PushError::NotSupported)?;
            let answer = self
                .http
                .post(url)
                .header("TTL", "86400")
                .header("Urgency", "high")
                .header("Content-Length", "0")
                .send()
                .await
                .map_err(|_| PushError::Failed)?;
            match answer.status().as_u16() {
                200..=299 => Ok(()),
                404 | 410 => Err(PushError::Gone),
                _ => Err(PushError::Failed),
            }
        })
    }
}

/// Sends each kind of address with its own sender; kinds without one are
/// [`PushError::NotSupported`].
pub struct Senders {
    /// UnifiedPush (always set up in the binary).
    pub unified_push: Option<Box<dyn PushSender>>,
    /// FCM (only with credentials).
    pub fcm: Option<Box<dyn PushSender>>,
}

impl PushSender for Senders {
    fn send<'a>(&'a self, to: &'a PushAddress) -> BoxFuture<'a, Result<(), PushError>> {
        let sender = match to {
            PushAddress::UnifiedPush(_) => self.unified_push.as_ref(),
            PushAddress::Fcm(_) => self.fcm.as_ref(),
        };
        match sender {
            Some(s) => s.send(to),
            None => Box::pin(async { Err(PushError::NotSupported) }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_public() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public(private.parse().unwrap()), "{private}");
        }
        for public in ["1.1.1.1", "2606:4700::1111", "159.69.1.1"] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn endpoints_into_the_servers_network_are_refused() {
        let up = UnifiedPush::new(Reach::default());
        for bad in [
            "http://ntfy.sh/up1",
            "https://127.0.0.1/up",
            "https://[::1]/up",
            "https://169.254.169.254/latest/meta-data",
            "https://10.0.0.1/",
            "https://user:pw@ntfy.sh/up",
            "file:///etc/passwd",
        ] {
            assert!(up.allowed(bad).is_none(), "{bad}");
        }
        assert!(up.allowed("https://ntfy.sh/upAbc?up=1").is_some());
        assert!(up.allowed("https://1.1.1.1/up").is_some());
    }

    #[test]
    fn a_host_list_limits_the_endpoints() {
        let up = UnifiedPush::new(Reach {
            allow_local: false,
            hosts: vec!["ntfy.example.org".into()],
        });
        assert!(up.allowed("https://NTFY.example.org/up1").is_some());
        assert!(up.allowed("https://ntfy.sh/up1").is_none());
    }

    #[test]
    fn a_test_network_may_allow_local_endpoints() {
        let up = UnifiedPush::new(Reach {
            allow_local: true,
            hosts: Vec::new(),
        });
        assert!(up.allowed("http://127.0.0.1:8080/up1").is_some());
    }

    #[test]
    fn kinds_without_a_sender_are_not_supported() {
        let s = Senders {
            unified_push: None,
            fcm: None,
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let r = rt.block_on(s.send(&PushAddress::Fcm("abc".into())));
        assert_eq!(r, Err(PushError::NotSupported));
    }
}
