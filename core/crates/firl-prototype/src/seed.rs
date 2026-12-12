//! Seeded randomness for reproducible simulator runs (roadmap 1.9).
//!
//! Normally every random value this crate needs (identity keys, recovery
//! secrets, nonces, salts, pickle keys) comes from the operating system.
//! After [`seed`] on a thread, they come from a deterministic stream
//! instead, so a whole run can be replayed from one number. The stream is
//! per thread, so tests running side by side don't disturb each other.
//!
//! **Simulator and tests only.** A seeded stream is predictable by design.

use std::cell::RefCell;

/// A deterministic stream of bytes: BLAKE3 of (domain, seed, counter).
/// Not for real keys; only for reproducible tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    domain: &'static str,
    seed: u64,
    counter: u64,
}

impl Stream {
    /// A stream for `seed`; `domain` keeps streams for different purposes
    /// (keys, the simulator's own choices) independent of each other.
    pub fn new(domain: &'static str, seed: u64) -> Self {
        Stream {
            domain,
            seed,
            counter: 0,
        }
    }

    /// Fills `out` with the next bytes of the stream.
    pub fn fill(&mut self, out: &mut [u8]) {
        for chunk in out.chunks_mut(32) {
            let block = firl_crypto::hash(&[
                self.domain.as_bytes(),
                &self.seed.to_le_bytes(),
                &self.counter.to_le_bytes(),
            ]);
            self.counter += 1;
            chunk.copy_from_slice(&block[..chunk.len()]);
        }
    }

    /// The next 64-bit number.
    pub fn next_u64(&mut self) -> u64 {
        let mut b = [0u8; 8];
        self.fill(&mut b);
        u64::from_le_bytes(b)
    }

    /// A number in `0..n` (`n` > 0). The tiny modulo bias doesn't matter
    /// for test schedules.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0)");
        self.next_u64() % n
    }

    /// `true` with probability `percent` / 100.
    pub fn chance(&mut self, percent: u8) -> bool {
        self.below(100) < u64::from(percent)
    }
}

thread_local! {
    static SEEDED: RefCell<Option<Stream>> = const { RefCell::new(None) };
}

/// From now on, this thread's random values come from `seed` (see the
/// module docs). Calling it again restarts the stream.
pub fn seed(seed: u64) {
    SEEDED.with(|s| *s.borrow_mut() = Some(Stream::new("firl-sim/keys", seed)));
}

/// Back to the operating system's randomness on this thread.
pub fn unseed() {
    SEEDED.with(|s| *s.borrow_mut() = None);
}

/// The seed this thread uses, if any.
pub fn current() -> Option<u64> {
    SEEDED.with(|s| s.borrow().as_ref().map(|st| st.seed))
}

/// Fills `out` from this thread's seeded stream; `false` (and `out`
/// untouched) if the thread isn't seeded.
pub fn fill_seeded(out: &mut [u8]) -> bool {
    SEEDED.with(|s| match s.borrow_mut().as_mut() {
        Some(stream) => {
            stream.fill(out);
            true
        }
        None => false,
    })
}

/// `N` random bytes: from the seeded stream if this thread is seeded,
/// otherwise from the operating system's secure random source.
///
/// Panics if the OS cannot provide randomness: carrying on without it
/// would create predictable values, so stopping is the safe choice.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    if !fill_seeded(&mut out) {
        getrandom::fill(&mut out).expect("OS random number generator unavailable");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_bytes_and_unseeded_is_random() {
        seed(42);
        let a: [u8; 40] = random_bytes();
        seed(42);
        let b: [u8; 40] = random_bytes();
        assert_eq!(a, b);
        assert_eq!(current(), Some(42));
        seed(43);
        let c: [u8; 40] = random_bytes();
        assert_ne!(a, c);
        unseed();
        assert_eq!(current(), None);
        let d: [u8; 40] = random_bytes();
        let e: [u8; 40] = random_bytes();
        assert_ne!(d, e);
    }

    #[test]
    fn domains_are_independent_and_below_stays_in_range() {
        let mut keys = Stream::new("a", 1);
        let mut world = Stream::new("b", 1);
        assert_ne!(keys.next_u64(), world.next_u64());
        for n in 1..50 {
            assert!(keys.below(n) < n);
        }
        let mut s = Stream::new("c", 9);
        assert!(!(0..100).any(|_| s.chance(0)));
        assert!((0..100).all(|_| s.chance(100)));
    }
}
