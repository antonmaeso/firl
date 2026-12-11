//! Spike S1: the smallest possible "Rust core" called from Kotlin via UniFFI.
//!
//! Proves three things the real core needs:
//! 1. plain calls (`hello`),
//! 2. async calls that don't freeze the UI (`slow_hello`),
//! 3. errors crossing the bridge as Kotlin exceptions (`checked_name`),
//!
//! Also: an object with state (`Counter`), like the future `FirlNode`.

uniffi::setup_scaffolding!();

/// Returns a greeting. Plain synchronous call.
#[uniffi::export]
pub fn hello(name: String) -> String {
    format!("Hello {name}, from Rust 🦀")
}

/// Async call: waits `delay_ms` on a Tokio timer, then greets.
/// On Kotlin this is a `suspend fun`, so the UI stays responsive.
#[uniffi::export(async_runtime = "tokio")]
pub async fn slow_hello(name: String, delay_ms: u64) -> String {
    tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
    format!("Hello {name}, after {delay_ms} ms")
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum NameError {
    #[error("name is empty")]
    Empty,
    #[error("name is too long ({len} > 32)")]
    TooLong { len: u32 },
}

/// Validates a name; errors become Kotlin exceptions (`NameException`).
#[uniffi::export]
pub fn checked_name(name: String) -> Result<String, NameError> {
    let len = name.chars().count();
    if len == 0 {
        Err(NameError::Empty)
    } else if len > 32 {
        Err(NameError::TooLong { len: len as u32 })
    } else {
        Ok(name)
    }
}

/// An object with state that lives in Rust, owned by Kotlin.
#[derive(uniffi::Object, Default)]
pub struct Counter {
    value: std::sync::Mutex<u64>,
}

#[uniffi::export]
impl Counter {
    #[uniffi::constructor]
    pub fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self::default())
    }

    /// Adds one and returns the new value.
    pub fn increment(&self) -> u64 {
        let mut v = self.value.lock().unwrap();
        *v += 1;
        *v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_mentions_name() {
        assert!(hello("Sam".into()).contains("Sam"));
    }

    #[test]
    fn checked_name_rejects_bad_names() {
        assert!(matches!(checked_name(String::new()), Err(NameError::Empty)));
        assert!(matches!(
            checked_name("x".repeat(40)),
            Err(NameError::TooLong { len: 40 })
        ));
        assert_eq!(checked_name("Sam".into()).unwrap(), "Sam");
    }

    #[test]
    fn counter_counts() {
        let c = Counter::new();
        assert_eq!(c.increment(), 1);
        assert_eq!(c.increment(), 2);
    }

    #[tokio::test]
    async fn slow_hello_waits() {
        let t = std::time::Instant::now();
        assert!(slow_hello("Sam".into(), 50).await.contains("50 ms"));
        assert!(t.elapsed().as_millis() >= 50);
    }
}
