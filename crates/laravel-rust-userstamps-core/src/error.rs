//! Error types and SQL column identifier validation for userstamps.

use std::fmt;

/// Maximum length of a userstamp SQL column identifier (64 ASCII bytes).
pub const MAX_COLUMN_NAME_LEN: usize = 64;

/// Errors returned by userstamps configuration and lifecycle operations.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UserstampsError {
    /// A configured userstamp column name is empty, too long, or contains characters outside
    /// `[A-Za-z_][A-Za-z0-9_]*`.
    InvalidColumnName {
        /// The rejected column name.
        column: String,
        /// Why the name was rejected.
        reason: &'static str,
    },
    /// A soft-delete or restore operation was invoked on a model that does not use soft deletes.
    SoftDeletesDisabled,
}

impl fmt::Display for UserstampsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidColumnName { column, reason } => {
                write!(f, "invalid userstamps column name `{column}`: {reason}")
            }
            Self::SoftDeletesDisabled => {
                write!(f, "soft deletes are not enabled on this model")
            }
        }
    }
}

impl std::error::Error for UserstampsError {}

/// Validates that `name` is a safe, portable SQL column identifier (`[A-Za-z_][A-Za-z0-9_]*`,
/// 1..=64 ASCII characters).
///
/// # Errors
///
/// Returns [`UserstampsError::InvalidColumnName`] when `name` is empty, exceeds
/// [`MAX_COLUMN_NAME_LEN`] bytes, starts with a digit or invalid byte, or contains characters
/// outside ASCII letters, ASCII digits, and `_`.
///
/// ```
/// use laravel_rust_userstamps_core::validate_column_name;
///
/// assert!(validate_column_name("created_by").is_ok());
/// assert!(validate_column_name("alt_updated_by_2").is_ok());
/// assert!(validate_column_name("").is_err());
/// assert!(validate_column_name("1created_by").is_err());
/// assert!(validate_column_name("created_by; DROP TABLE users").is_err());
/// ```
pub fn validate_column_name(name: &str) -> Result<(), UserstampsError> {
    if name.is_empty() {
        return Err(UserstampsError::InvalidColumnName {
            column: name.to_owned(),
            reason: "column name must not be empty",
        });
    }
    if name.len() > MAX_COLUMN_NAME_LEN {
        return Err(UserstampsError::InvalidColumnName {
            column: name.to_owned(),
            reason: "column name exceeds 64 bytes",
        });
    }
    let bytes = name.as_bytes();
    if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return Err(UserstampsError::InvalidColumnName {
            column: name.to_owned(),
            reason: "column name must start with an ASCII letter or underscore",
        });
    }
    if !bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_') {
        return Err(UserstampsError::InvalidColumnName {
            column: name.to_owned(),
            reason: "column name may contain only ASCII letters, digits, and underscores",
        });
    }
    Ok(())
}
