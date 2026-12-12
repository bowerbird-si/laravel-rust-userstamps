//! Rust port of wildside/userstamps: automatically maintain created_by, updated_by and deleted_by columns on Laravel for Rust models.
//!
//! Upstream: <https://github.com/mattiverse/Laravel-Userstamps>
//!
//! ```
//! assert_eq!(laravel_rust_userstamps::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_userstamps::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
