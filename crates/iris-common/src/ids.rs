use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Generate a short, prefixed unique identifier such as `conv_3f9a1c2b8e4d`.
pub fn new_id(prefix: &str) -> String {
    let raw = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &raw[..12])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_prefixed_and_unique() {
        let a = new_id("conv");
        let b = new_id("conv");
        assert!(a.starts_with("conv_"));
        assert_eq!(a.len(), 5 + 12);
        assert_ne!(a, b);
    }

    #[test]
    fn timestamps_are_reasonable() {
        assert!(now_ms() > 1_700_000_000_000);
    }
}
