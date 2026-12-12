//! Migration column definitions mirroring the 8 Blueprint macros in
//! `Mattiverse\Userstamps\UserstampsServiceProvider`.

use std::borrow::Cow;

use crate::{
    DEFAULT_CREATED_BY, DEFAULT_DELETED_BY, DEFAULT_UPDATED_BY, UserstampsError, validate_column_name,
};

/// Logical SQL column type for a userstamp migration column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MigrationColumnType {
    /// Unsigned big integer foreign ID (`Blueprint::foreignId(...)->nullable()` in PHP).
    UnsignedBigInteger,
    /// UUID foreign ID (`Blueprint::foreignUuid(...)->nullable()` in PHP).
    Uuid,
}

/// A single column added by a userstamps migration helper.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MigrationColumn {
    /// Column name.
    pub name: Cow<'static, str>,
    /// Logical column type.
    pub column_type: MigrationColumnType,
    /// Whether the column is nullable (always `true` for standard userstamps macros).
    pub nullable: bool,
}

impl MigrationColumn {
    /// Creates and validates a [`MigrationColumn`].
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if `name` fails [`validate_column_name`].
    pub fn new(
        name: impl Into<Cow<'static, str>>,
        column_type: MigrationColumnType,
        nullable: bool,
    ) -> Result<Self, UserstampsError> {
        let name = name.into();
        validate_column_name(&name)?;
        Ok(Self {
            name,
            column_type,
            nullable,
        })
    }
}

/// Schema migration operation corresponding to one of the PHP Blueprint macros.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MigrationOp {
    /// Add one or more userstamp columns.
    Add(Vec<MigrationColumn>),
    /// Drop one or more userstamp columns by name.
    Drop(Vec<Cow<'static, str>>),
}

impl MigrationOp {
    /// Validates every SQL column identifier referenced by this migration operation.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if any column name fails
    /// [`validate_column_name`].
    pub fn validate(&self) -> Result<(), UserstampsError> {
        match self {
            Self::Add(columns) => {
                for column in columns {
                    validate_column_name(&column.name)?;
                }
            }
            Self::Drop(names) => {
                for name in names {
                    validate_column_name(name)?;
                }
            }
        }
        Ok(())
    }
}

/// Constructors for the 8 migration operations registered by PHP's `UserstampsServiceProvider`.
#[derive(Clone, Copy, Debug)]
pub struct MigrationSpec;

impl MigrationSpec {
    /// Adds nullable `created_by` and `updated_by` unsigned big integer columns
    /// (`Blueprint::userstamps()` in PHP).
    #[must_use]
    pub fn userstamps() -> MigrationOp {
        MigrationOp::Add(vec![
            MigrationColumn {
                name: Cow::Borrowed(DEFAULT_CREATED_BY),
                column_type: MigrationColumnType::UnsignedBigInteger,
                nullable: true,
            },
            MigrationColumn {
                name: Cow::Borrowed(DEFAULT_UPDATED_BY),
                column_type: MigrationColumnType::UnsignedBigInteger,
                nullable: true,
            },
        ])
    }

    /// Adds a nullable `deleted_by` unsigned big integer column
    /// (`Blueprint::userstampSoftDeletes()` in PHP).
    #[must_use]
    pub fn userstamp_soft_deletes() -> MigrationOp {
        MigrationOp::Add(vec![MigrationColumn {
            name: Cow::Borrowed(DEFAULT_DELETED_BY),
            column_type: MigrationColumnType::UnsignedBigInteger,
            nullable: true,
        }])
    }

    /// Drops `created_by` and `updated_by` (`Blueprint::dropUserstamps()` in PHP).
    #[must_use]
    pub fn drop_userstamps() -> MigrationOp {
        MigrationOp::Drop(vec![
            Cow::Borrowed(DEFAULT_CREATED_BY),
            Cow::Borrowed(DEFAULT_UPDATED_BY),
        ])
    }

    /// Drops `deleted_by` (`Blueprint::dropUserstampSoftDeletes()` in PHP).
    #[must_use]
    pub fn drop_userstamp_soft_deletes() -> MigrationOp {
        MigrationOp::Drop(vec![Cow::Borrowed(DEFAULT_DELETED_BY)])
    }

    /// Adds nullable `created_by` and `updated_by` UUID columns
    /// (`Blueprint::userstampsUuid()` in PHP).
    #[must_use]
    pub fn userstamps_uuid() -> MigrationOp {
        MigrationOp::Add(vec![
            MigrationColumn {
                name: Cow::Borrowed(DEFAULT_CREATED_BY),
                column_type: MigrationColumnType::Uuid,
                nullable: true,
            },
            MigrationColumn {
                name: Cow::Borrowed(DEFAULT_UPDATED_BY),
                column_type: MigrationColumnType::Uuid,
                nullable: true,
            },
        ])
    }

    /// Adds a nullable `deleted_by` UUID column (`Blueprint::userstampsUuidSoftDeletes()` in PHP).
    #[must_use]
    pub fn userstamps_uuid_soft_deletes() -> MigrationOp {
        MigrationOp::Add(vec![MigrationColumn {
            name: Cow::Borrowed(DEFAULT_DELETED_BY),
            column_type: MigrationColumnType::Uuid,
            nullable: true,
        }])
    }

    /// Drops `created_by` and `updated_by` UUID columns (`Blueprint::dropUserstampsUuid()` in PHP).
    #[must_use]
    pub fn drop_userstamps_uuid() -> MigrationOp {
        Self::drop_userstamps()
    }

    /// Drops `deleted_by` UUID column (`Blueprint::dropUserstampsUuidSoftDeletes()` in PHP).
    #[must_use]
    pub fn drop_userstamps_uuid_soft_deletes() -> MigrationOp {
        Self::drop_userstamp_soft_deletes()
    }

    /// Adds custom-named `created_by` and `updated_by` columns of the given type.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if either name is invalid.
    pub fn custom_userstamps(
        created_by: impl Into<Cow<'static, str>>,
        updated_by: impl Into<Cow<'static, str>>,
        column_type: MigrationColumnType,
    ) -> Result<MigrationOp, UserstampsError> {
        let created_by = created_by.into();
        let updated_by = updated_by.into();
        validate_column_name(&created_by)?;
        validate_column_name(&updated_by)?;
        Ok(MigrationOp::Add(vec![
            MigrationColumn {
                name: created_by,
                column_type,
                nullable: true,
            },
            MigrationColumn {
                name: updated_by,
                column_type,
                nullable: true,
            },
        ]))
    }

    /// Adds a custom-named `deleted_by` column of the given type.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if the name is invalid.
    pub fn custom_soft_delete(
        deleted_by: impl Into<Cow<'static, str>>,
        column_type: MigrationColumnType,
    ) -> Result<MigrationOp, UserstampsError> {
        let deleted_by = deleted_by.into();
        validate_column_name(&deleted_by)?;
        Ok(MigrationOp::Add(vec![MigrationColumn {
            name: deleted_by,
            column_type,
            nullable: true,
        }]))
    }
}
