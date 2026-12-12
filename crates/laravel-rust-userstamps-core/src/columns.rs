//! Column name configuration for `created_by`, `updated_by`, and `deleted_by`.

use std::borrow::Cow;

use crate::{UserstampsError, validate_column_name};

/// Default column name for the creating user (`CREATED_BY` default in PHP `wildside/userstamps`).
pub const DEFAULT_CREATED_BY: &str = "created_by";

/// Default column name for the last updating user (`UPDATED_BY` default in PHP `wildside/userstamps`).
pub const DEFAULT_UPDATED_BY: &str = "updated_by";

/// Default column name for the soft-deleting user (`DELETED_BY` default in PHP `wildside/userstamps`).
pub const DEFAULT_DELETED_BY: &str = "deleted_by";

/// Configured database column names for a userstamped model.
///
/// Mirrors `getCreatedByColumn()`, `getUpdatedByColumn()`, and `getDeletedByColumn()` on PHP's
/// `Mattiverse\Userstamps\Traits\Userstamps` trait. Setting any column to `None` disables stamping
/// for that column, matching `const CREATED_BY = null` (or `UPDATED_BY` / `DELETED_BY`) in PHP.
///
/// Every non-`None` column name is validated at construction with [`validate_column_name`].
///
/// ```
/// use laravel_rust_userstamps_core::ColumnConfig;
///
/// let default_cols = ColumnConfig::default();
/// assert_eq!(default_cols.created_by(), Some("created_by"));
/// assert_eq!(default_cols.updated_by(), Some("updated_by"));
/// assert_eq!(default_cols.deleted_by(), Some("deleted_by"));
///
/// let custom = ColumnConfig::builder()
///     .created_by("alt_created_by")
///     .updated_by("alt_updated_by")
///     .without_deleted_by()
///     .build()
///     .expect("valid identifiers");
/// assert_eq!(custom.created_by(), Some("alt_created_by"));
/// assert_eq!(custom.deleted_by(), None);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnConfig {
    created_by: Option<Cow<'static, str>>,
    updated_by: Option<Cow<'static, str>>,
    deleted_by: Option<Cow<'static, str>>,
}

impl Default for ColumnConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl ColumnConfig {
    /// Returns the default column configuration (`created_by`, `updated_by`, `deleted_by`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            created_by: Some(Cow::Borrowed(DEFAULT_CREATED_BY)),
            updated_by: Some(Cow::Borrowed(DEFAULT_UPDATED_BY)),
            deleted_by: Some(Cow::Borrowed(DEFAULT_DELETED_BY)),
        }
    }

    /// Returns a configuration with all three columns disabled (`None`), matching a PHP model that
    /// sets `CREATED_BY = null`, `UPDATED_BY = null`, and `DELETED_BY = null`.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            created_by: None,
            updated_by: None,
            deleted_by: None,
        }
    }

    /// Starts a builder initialized with the default column names (`created_by`, `updated_by`,
    /// `deleted_by`).
    #[must_use]
    pub fn builder() -> ColumnConfigBuilder {
        ColumnConfigBuilder::default()
    }

    /// Returns the `created_by` column name, or `None` when disabled
    /// (`Userstamps::getCreatedByColumn()` in PHP).
    #[must_use]
    pub fn created_by(&self) -> Option<&str> {
        self.created_by.as_deref()
    }

    /// Returns the `updated_by` column name, or `None` when disabled
    /// (`Userstamps::getUpdatedByColumn()` in PHP).
    #[must_use]
    pub fn updated_by(&self) -> Option<&str> {
        self.updated_by.as_deref()
    }

    /// Returns the `deleted_by` column name, or `None` when disabled
    /// (`Userstamps::getDeletedByColumn()` in PHP).
    #[must_use]
    pub fn deleted_by(&self) -> Option<&str> {
        self.deleted_by.as_deref()
    }
}

/// Builder for [`ColumnConfig`] that validates every configured SQL column name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnConfigBuilder {
    created_by: Option<Cow<'static, str>>,
    updated_by: Option<Cow<'static, str>>,
    deleted_by: Option<Cow<'static, str>>,
}

impl Default for ColumnConfigBuilder {
    fn default() -> Self {
        Self {
            created_by: Some(Cow::Borrowed(DEFAULT_CREATED_BY)),
            updated_by: Some(Cow::Borrowed(DEFAULT_UPDATED_BY)),
            deleted_by: Some(Cow::Borrowed(DEFAULT_DELETED_BY)),
        }
    }
}

impl ColumnConfigBuilder {
    /// Sets a custom `created_by` column name (`const CREATED_BY = '...'` in PHP).
    #[must_use]
    pub fn created_by(mut self, name: impl Into<Cow<'static, str>>) -> Self {
        self.created_by = Some(name.into());
        self
    }

    /// Disables the `created_by` column (`const CREATED_BY = null` in PHP).
    #[must_use]
    pub fn without_created_by(mut self) -> Self {
        self.created_by = None;
        self
    }

    /// Sets or disables the `created_by` column from an `Option`.
    #[must_use]
    pub fn created_by_opt(mut self, name: Option<impl Into<Cow<'static, str>>>) -> Self {
        self.created_by = name.map(Into::into);
        self
    }

    /// Sets a custom `updated_by` column name (`const UPDATED_BY = '...'` in PHP).
    #[must_use]
    pub fn updated_by(mut self, name: impl Into<Cow<'static, str>>) -> Self {
        self.updated_by = Some(name.into());
        self
    }

    /// Disables the `updated_by` column (`const UPDATED_BY = null` in PHP).
    #[must_use]
    pub fn without_updated_by(mut self) -> Self {
        self.updated_by = None;
        self
    }

    /// Sets or disables the `updated_by` column from an `Option`.
    #[must_use]
    pub fn updated_by_opt(mut self, name: Option<impl Into<Cow<'static, str>>>) -> Self {
        self.updated_by = name.map(Into::into);
        self
    }

    /// Sets a custom `deleted_by` column name (`const DELETED_BY = '...'` in PHP).
    #[must_use]
    pub fn deleted_by(mut self, name: impl Into<Cow<'static, str>>) -> Self {
        self.deleted_by = Some(name.into());
        self
    }

    /// Disables the `deleted_by` column (`const DELETED_BY = null` in PHP).
    #[must_use]
    pub fn without_deleted_by(mut self) -> Self {
        self.deleted_by = None;
        self
    }

    /// Sets or disables the `deleted_by` column from an `Option`.
    #[must_use]
    pub fn deleted_by_opt(mut self, name: Option<impl Into<Cow<'static, str>>>) -> Self {
        self.deleted_by = name.map(Into::into);
        self
    }

    /// Validates all configured column names and returns the [`ColumnConfig`].
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if any enabled column name fails
    /// [`validate_column_name`].
    pub fn build(self) -> Result<ColumnConfig, UserstampsError> {
        if let Some(name) = &self.created_by {
            validate_column_name(name)?;
        }
        if let Some(name) = &self.updated_by {
            validate_column_name(name)?;
        }
        if let Some(name) = &self.deleted_by {
            validate_column_name(name)?;
        }
        Ok(ColumnConfig {
            created_by: self.created_by,
            updated_by: self.updated_by,
            deleted_by: self.deleted_by,
        })
    }
}
