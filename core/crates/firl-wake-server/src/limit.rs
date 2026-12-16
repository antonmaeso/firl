//! The rate limit, in memory only (ADR 0046).
//!
//! Two token buckets: one per **sender** (the network the request came
//! from: an IPv4 address or an IPv6 /64) and one per **recipient** (the push
//! address inside the token, so every contact's copy counts together).
//! Neither is kept as such: each is a keyed BLAKE3 hash under a key made at
//! start and never written anywhere, cut to 16 bytes. A bucket that has
//! filled up again is the same as no bucket, so it is dropped; a restart
//! forgets everything, which only makes the limit start fresh.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Instant;

/// How many requests a bucket allows: `burst` at once, then `per_sec`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rule {
    /// Requests allowed at once.
    pub burst: f64,
    /// Requests allowed per second after that.
    pub per_sec: f64,
}

/// The limits for senders and recipients.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rules {
    /// Per sender network.
    pub sender: Rule,
    /// Per push address.
    pub recipient: Rule,
    /// Buckets kept at most, per kind; beyond that new ones are refused
    /// (memory stays bounded under a flood).
    pub max_entries: usize,
}

impl Default for Rules {
    /// A phone wakes one contact per message to someone out of reach, and
    /// at most once a minute per contact (`firl-node`). Many phones can
    /// share an address (carrier NAT), so senders get a generous limit;
    /// recipients get 3 at once and then one every 20 seconds.
    fn default() -> Self {
        Rules {
            sender: Rule {
                burst: 60.0,
                per_sec: 10.0,
            },
            recipient: Rule {
                burst: 3.0,
                per_sec: 1.0 / 20.0,
            },
            max_entries: 200_000,
        }
    }
}

type Id = [u8; 16];

#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    at: Instant,
}

fn take(map: &mut HashMap<Id, Bucket>, rule: Rule, max: usize, id: Id, now: Instant) -> bool {
    if !map.contains_key(&id) && map.len() >= max {
        // Drop the buckets that have filled up again; they mean nothing.
        map.retain(|_, b| level(b, rule, now) < rule.burst);
        if map.len() >= max {
            return false;
        }
    }
    let b = map.entry(id).or_insert(Bucket {
        tokens: rule.burst,
        at: now,
    });
    b.tokens = level(b, rule, now);
    b.at = now;
    if b.tokens >= 1.0 {
        b.tokens -= 1.0;
        true
    } else {
        false
    }
}

fn level(b: &Bucket, rule: Rule, now: Instant) -> f64 {
    let secs = now.saturating_duration_since(b.at).as_secs_f64();
    (b.tokens + secs * rule.per_sec).min(rule.burst)
}

/// Every bucket, in memory.
pub struct Limiter {
    key: [u8; 32],
    rules: Rules,
    senders: HashMap<Id, Bucket>,
    recipients: HashMap<Id, Bucket>,
}

impl Limiter {
    /// Empty, with a fresh random hashing key.
    pub fn new(rules: Rules) -> Self {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("the system has no random source");
        Limiter {
            key,
            rules,
            senders: HashMap::new(),
            recipients: HashMap::new(),
        }
    }

    fn id(&self, domain: u8, data: &[u8]) -> Id {
        let mut h = blake3::Hasher::new_keyed(&self.key);
        h.update(&[domain]);
        h.update(data);
        let mut id = [0u8; 16];
        id.copy_from_slice(&h.finalize().as_bytes()[..16]);
        id
    }

    /// May `from` send one more request now?
    pub fn sender(&mut self, from: IpAddr, now: Instant) -> bool {
        let net: Vec<u8> = match from.to_canonical() {
            IpAddr::V4(a) => a.octets().to_vec(),
            // One phone usually holds a whole /64.
            IpAddr::V6(a) => a.octets()[..8].to_vec(),
        };
        let id = self.id(1, &net);
        take(
            &mut self.senders,
            self.rules.sender,
            self.rules.max_entries,
            id,
            now,
        )
    }

    /// May the phone at `address` be woken once more now?
    pub fn recipient(&mut self, address: &[u8], now: Instant) -> bool {
        let id = self.id(2, address);
        take(
            &mut self.recipients,
            self.rules.recipient,
            self.rules.max_entries,
            id,
            now,
        )
    }

    /// Buckets held now (senders, recipients), for tests.
    pub fn held(&self) -> (usize, usize) {
        (self.senders.len(), self.recipients.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn rules() -> Rules {
        Rules {
            sender: Rule {
                burst: 5.0,
                per_sec: 1.0,
            },
            recipient: Rule {
                burst: 2.0,
                per_sec: 0.1,
            },
            max_entries: 4,
        }
    }

    #[test]
    fn a_recipient_gets_a_burst_then_waits() {
        let mut l = Limiter::new(rules());
        let t = Instant::now();
        assert!(l.recipient(b"a", t));
        assert!(l.recipient(b"a", t));
        assert!(!l.recipient(b"a", t), "burst used up");
        assert!(l.recipient(b"b", t), "others aren't affected");
        assert!(!l.recipient(b"a", t + Duration::from_secs(9)));
        assert!(l.recipient(b"a", t + Duration::from_secs(10)), "refilled");
    }

    #[test]
    fn a_sender_network_shares_one_bucket() {
        let mut l = Limiter::new(rules());
        let t = Instant::now();
        let a: IpAddr = "2001:db8::1".parse().unwrap();
        let b: IpAddr = "2001:db8::ffff".parse().unwrap();
        let other: IpAddr = "2001:db8:1::1".parse().unwrap();
        for i in 0..5 {
            assert!(l.sender(if i % 2 == 0 { a } else { b }, t));
        }
        assert!(!l.sender(b, t), "same /64");
        assert!(l.sender(other, t), "another /64");
        let v4: IpAddr = "192.0.2.1".parse().unwrap();
        let mapped: IpAddr = "::ffff:192.0.2.1".parse().unwrap();
        for _ in 0..5 {
            assert!(l.sender(v4, t));
        }
        assert!(
            !l.sender(mapped, t),
            "an IPv4-mapped address is the same sender"
        );
        assert!(l.sender(v4, t + Duration::from_secs(1)));
    }

    #[test]
    fn memory_stays_bounded_and_full_buckets_are_dropped() {
        let mut l = Limiter::new(rules());
        let t = Instant::now();
        for i in 0..4u8 {
            assert!(l.recipient(&[i], t));
        }
        assert!(!l.recipient(&[9], t), "table full of fresh buckets");
        assert_eq!(l.held().1, 4);
        // Twenty seconds later every bucket is full again: room for more.
        let later = t + Duration::from_secs(20);
        assert!(l.recipient(&[9], later));
        assert_eq!(l.held().1, 1);
    }

    #[test]
    fn nothing_held_is_the_address_itself() {
        let mut l = Limiter::new(rules());
        let address = b"https://push.example/secret-topic";
        l.recipient(address, Instant::now());
        let ids: Vec<Id> = l.recipients.keys().copied().collect();
        assert_eq!(ids.len(), 1);
        assert!(!address.windows(16).any(|w| w == ids[0]));
        // Another process (another key) hashes it differently.
        let mut m = Limiter::new(rules());
        m.recipient(address, Instant::now());
        assert_ne!(m.recipients.keys().next(), Some(&ids[0]));
    }
}
