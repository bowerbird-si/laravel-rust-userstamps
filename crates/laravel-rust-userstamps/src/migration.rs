//! Schema migration helpers matching the 8 `Blueprint` macros in
//! `Mattiverse\Userstamps\UserstampsServiceProvider`.

use laravel::db::schema::Blueprint;
use laravel_rust_userstamps_core::{
    DEFAULT_CREATED_BY, DEFAULT_DELETED_BY, DEFAULT_UPDATED_BY, MigrationColumnType, MigrationOp,
    UserstampsError, validate_column_name,
};

/// Extension trait adding userstamps column helpers to [`laravel::db::schema::Blueprint`].
///
/// Mirrors the 8 Blueprint macros registered by PHP's `UserstampsServiceProvider`:
///
/// - [`userstamps`](Self::userstamps) (`$table->userstamps()`)
/// - [`userstamp_soft_deletes`](Self::userstamp_soft_deletes) (`$table->userstampSoftDeletes()`)
/// - [`drop_userstamps`](Self::drop_userstamps) (`$table->dropUserstamps()`)
/// - [`drop_userstamp_soft_deletes`](Self::drop_userstamp_soft_deletes) (`$table->dropUserstampSoftDeletes()`)
/// - [`userstamps_uuid`](Self::userstamps_uuid) (`$table->userstampsUuid()`)
/// - [`userstamps_uuid_soft_deletes`](Self::userstamps_uuid_soft_deletes) (`$table->userstampsUuidSoftDeletes()`)
/// - [`drop_userstamps_uuid`](Self::drop_userstamps_uuid) (`$table->dropUserstampsUuid()`)
/// - [`drop_userstamps_uuid_soft_deletes`](Self::drop_userstamps_uuid_soft_deletes) (`$table->dropUserstampsUuidSoftDeletes()`)
///
/// ```no_run
/// # async fn example(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
/// use laravel_rust_userstamps::UserstampsBlueprintExt as _;
///
/// tx.schema()
///     .create("posts", |table| {
///         table.id();
///         table.string("title");
///         table.timestamps();
///         table.soft_deletes();
///         table.userstamps();
///         table.userstamp_soft_deletes();
///     })
///     .await?;
/// # Ok(()) }
/// ```
pub trait UserstampsBlueprintExt {
    /// Adds nullable unsigned big integer `created_by` and `updated_by` columns
    /// (`Blueprint::userstamps()` in PHP).
    fn userstamps(&mut self);

    /// Adds a nullable unsigned big integer `deleted_by` column
    /// (`Blueprint::userstampSoftDeletes()` in PHP).
    fn userstamp_soft_deletes(&mut self);

    /// Drops `created_by` and `updated_by` columns (`Blueprint::dropUserstamps()` in PHP).
    fn drop_userstamps(&mut self);

    /// Drops the `deleted_by` column (`Blueprint::dropUserstampSoftDeletes()` in PHP).
    fn drop_userstamp_soft_deletes(&mut self);

    /// Adds nullable UUID `created_by` and `updated_by` columns
    /// (`Blueprint::userstampsUuid()` in PHP).
    fn userstamps_uuid(&mut self);

    /// Adds a nullable UUID `deleted_by` column
    /// (`Blueprint::userstampsUuidSoftDeletes()` in PHP).
    fn userstamps_uuid_soft_deletes(&mut self);

    /// Drops UUID `created_by` and `updated_by` columns (`Blueprint::dropUserstampsUuid()` in PHP).
    fn drop_userstamps_uuid(&mut self);

    /// Drops the UUID `deleted_by` column (`Blueprint::dropUserstampsUuidSoftDeletes()` in PHP).
    fn drop_userstamps_uuid_soft_deletes(&mut self);

    /// Adds nullable unsigned big integer userstamp columns with custom names.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if either column name is invalid.
    fn userstamps_with(&mut self, created_by: &str, updated_by: &str) -> Result<(), UserstampsError>;

    /// Adds a nullable unsigned big integer soft-delete userstamp column with a custom name.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if `deleted_by` is invalid.
    fn userstamp_soft_deletes_with(&mut self, deleted_by: &str) -> Result<(), UserstampsError>;

    /// Adds nullable UUID userstamp columns with custom names.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if either column name is invalid.
    fn userstamps_uuid_with(&mut self, created_by: &str, updated_by: &str) -> Result<(), UserstampsError>;

    /// Adds a nullable UUID soft-delete userstamp column with a custom name.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if `deleted_by` is invalid.
    fn userstamps_uuid_soft_deletes_with(&mut self, deleted_by: &str) -> Result<(), UserstampsError>;

    /// Validates and applies a [`MigrationOp`] produced by
    /// [`laravel_rust_userstamps_core::MigrationSpec`] or constructed manually.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if any column name in `op` fails
    /// [`validate_column_name`].
    fn apply_userstamps_migration(&mut self, op: &MigrationOp) -> Result<(), UserstampsError>;
}

impl UserstampsBlueprintExt for Blueprint {
    fn userstamps(&mut self) {
        self.foreign_id(DEFAULT_CREATED_BY).nullable();
        self.foreign_id(DEFAULT_UPDATED_BY).nullable();
    }

    fn userstamp_soft_deletes(&mut self) {
        self.foreign_id(DEFAULT_DELETED_BY).nullable();
    }

    fn drop_userstamps(&mut self) {
        self.drop_column([DEFAULT_CREATED_BY, DEFAULT_UPDATED_BY]);
    }

    fn drop_userstamp_soft_deletes(&mut self) {
        self.drop_column(DEFAULT_DELETED_BY);
    }

    fn userstamps_uuid(&mut self) {
        self.foreign_uuid(DEFAULT_CREATED_BY).nullable();
        self.foreign_uuid(DEFAULT_UPDATED_BY).nullable();
    }

    fn userstamps_uuid_soft_deletes(&mut self) {
        self.foreign_uuid(DEFAULT_DELETED_BY).nullable();
    }

    fn drop_userstamps_uuid(&mut self) {
        self.drop_column([DEFAULT_CREATED_BY, DEFAULT_UPDATED_BY]);
    }

    fn drop_userstamps_uuid_soft_deletes(&mut self) {
        self.drop_column(DEFAULT_DELETED_BY);
    }

    fn userstamps_with(&mut self, created_by: &str, updated_by: &str) -> Result<(), UserstampsError> {
        validate_column_name(created_by)?;
        validate_column_name(updated_by)?;
        self.foreign_id(created_by).nullable();
        self.foreign_id(updated_by).nullable();
        Ok(())
    }

    fn userstamp_soft_deletes_with(&mut self, deleted_by: &str) -> Result<(), UserstampsError> {
        validate_column_name(deleted_by)?;
        self.foreign_id(deleted_by).nullable();
        Ok(())
    }

    fn userstamps_uuid_with(&mut self, created_by: &str, updated_by: &str) -> Result<(), UserstampsError> {
        validate_column_name(created_by)?;
        validate_column_name(updated_by)?;
        self.foreign_uuid(created_by).nullable();
        self.foreign_uuid(updated_by).nullable();
        Ok(())
    }

    fn userstamps_uuid_soft_deletes_with(&mut self, deleted_by: &str) -> Result<(), UserstampsError> {
        validate_column_name(deleted_by)?;
        self.foreign_uuid(deleted_by).nullable();
        Ok(())
    }

    fn apply_userstamps_migration(&mut self, op: &MigrationOp) -> Result<(), UserstampsError> {
        op.validate()?;
        match op {
            MigrationOp::Add(columns) => {
                for column in columns {
                    let def = match column.column_type {
                        MigrationColumnType::UnsignedBigInteger => self.foreign_id(column.name.as_ref()),
                        MigrationColumnType::Uuid => self.foreign_uuid(column.name.as_ref()),
                        _ => self.foreign_id(column.name.as_ref()),
                    };
                    if column.nullable {
                        def.nullable();
                    }
                }
            }
            MigrationOp::Drop(names) => {
                let cols: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
                self.drop_column(cols);
            }
            _ => {}
        }
        Ok(())
    }
}
