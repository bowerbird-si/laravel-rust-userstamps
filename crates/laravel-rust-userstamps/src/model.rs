//! Model trait, lifecycle hook helpers, soft-delete/restore operations, relationship lookups,
//! and bulk query extensions for Laravel for Rust 0.3 models.

use std::collections::HashSet;
use std::fmt;

use laravel::db::{self, Builder, Nullable, Value, Values, col};
use laravel::model::{Changes, Column, Draft, Model};
use laravel::time::Timestamp;
use laravel_rust_userstamps_core::{
    ColumnConfig, UserstampsError, plan_bulk_delete, plan_bulk_update, plan_creating, plan_deleting,
    plan_restoring, plan_updating,
};

use crate::scope::Userstamps;

/// Marker trait for user identifier types that can be stored in `created_by`, `updated_by`, and
/// `deleted_by` columns.
///
/// Automatically implemented for every type that converts into a nullable SQL [`Value`]
/// (`i16`, `i32`, `i64`, `u16`, `u32`, `u64`, `String`, `Uuid`, `Ulid`, and compatible newtypes).
pub trait StampId: Clone + Eq + fmt::Debug + Into<Value<'static>> + Nullable + Send + Sync + 'static {}

impl<T> StampId for T where
    T: Clone + Eq + fmt::Debug + Into<Value<'static>> + Nullable + Send + Sync + 'static
{
}

/// Declares how a Laravel for Rust `#[model(hooks)]` struct stores its userstamp columns.
///
/// Mirrors PHP's `Mattiverse\Userstamps\Traits\Userstamps` trait. Implement this trait manually or
/// with [`crate::impl_userstamps!`], and delegate your model's [`laravel::model::Hooks`] methods
/// to [`creating`], [`updating`], and [`deleting`] (or use [`crate::userstamps_hooks!`]).
pub trait HasUserstamps: Model {
    /// The type of user ID stored in the stamp columns (for example `i64`, `u64`, `Uuid`, or
    /// `String`).
    type UserId: StampId;

    /// Whether this model uses soft deletes (`Userstamps::usingSoftDeletes()` in PHP).
    ///
    /// When `true`, also implement [`Self::deleted_at_column`], [`Self::deleted_at_value`], and
    /// [`Self::set_deleted_at_value`] (and [`Self::deleted_by_column`] unless disabled).
    const USES_SOFT_DELETES: bool = false;

    /// The `created_by` column, or `None` to disable stamping `created_by` (`CREATED_BY` in PHP).
    #[must_use]
    fn created_by_column() -> Option<Column<Self, Option<Self::UserId>>>;

    /// The `updated_by` column, or `None` to disable stamping `updated_by` (`UPDATED_BY` in PHP).
    #[must_use]
    fn updated_by_column() -> Option<Column<Self, Option<Self::UserId>>>;

    /// The `deleted_by` column, or `None` to disable stamping `deleted_by` (`DELETED_BY` in PHP).
    #[must_use]
    fn deleted_by_column() -> Option<Column<Self, Option<Self::UserId>>> {
        None
    }

    /// The nullable `deleted_at` timestamp column for soft-deleting models.
    #[must_use]
    fn deleted_at_column() -> Option<Column<Self, Option<Timestamp>>> {
        None
    }

    /// Returns the model's current `created_by` value.
    #[must_use]
    fn created_by_value(&self) -> Option<&Self::UserId> {
        None
    }

    /// Sets the model's `created_by` field in memory.
    fn set_created_by_value(&mut self, _value: Option<Self::UserId>) {}

    /// Returns the model's current `updated_by` value.
    #[must_use]
    fn updated_by_value(&self) -> Option<&Self::UserId> {
        None
    }

    /// Sets the model's `updated_by` field in memory.
    fn set_updated_by_value(&mut self, _value: Option<Self::UserId>) {}

    /// Returns the model's current `deleted_by` value.
    #[must_use]
    fn deleted_by_value(&self) -> Option<&Self::UserId> {
        None
    }

    /// Sets the model's `deleted_by` field in memory.
    fn set_deleted_by_value(&mut self, _value: Option<Self::UserId>) {}

    /// Returns the model's current `deleted_at` timestamp.
    #[must_use]
    fn deleted_at_value(&self) -> Option<Timestamp> {
        None
    }

    /// Sets the model's `deleted_at` field in memory.
    fn set_deleted_at_value(&mut self, _value: Option<Timestamp>) {}

    /// Builds and validates the [`ColumnConfig`] for this model.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::InvalidColumnName`] if any enabled column name fails
    /// [`laravel_rust_userstamps_core::validate_column_name`].
    fn column_config() -> Result<ColumnConfig, UserstampsError> {
        ColumnConfig::builder()
            .created_by_opt(Self::created_by_column().map(|c| c.name()))
            .updated_by_opt(Self::updated_by_column().map(|c| c.name()))
            .deleted_by_opt(Self::deleted_by_column().map(|c| c.name()))
            .build()
    }
}

fn core_err(err: UserstampsError) -> laravel::Error {
    laravel::Error::from(err)
}

fn connection_for<M: Model>() -> laravel::Result<db::Connection> {
    match M::META.connection {
        Some(name) => db::connection(name),
        None => db::default_connection(),
    }
}

fn connection_name_for<M: Model>() -> String {
    if let Some(name) = M::META.connection {
        return name.to_owned();
    }
    db::default_connection()
        .map(|conn| conn.name().to_owned())
        .unwrap_or_default()
}

fn table_for<M: Model>() -> laravel::Result<Builder> {
    match M::META.connection {
        Some(name) => Ok(db::connection(name)?.table(M::META.table)),
        None => Ok(db::table(M::META.table)),
    }
}

fn model_key_value<M: Model>(model: &M) -> laravel::Result<Value<'static>> {
    let key_name = M::META.key.name();
    let field = M::META
        .columns
        .iter()
        .find(|f| f.name == key_name)
        .ok_or_else(|| {
            laravel::Error::from(std::io::Error::other(format!(
                "model `{}` metadata is missing key column `{key_name}`",
                M::META.name
            )))
        })?;
    Ok((field.value)(model).into_owned())
}

fn key_repr_from_value(value: &Value<'static>) -> String {
    match value {
        Value::SmallInteger(Some(v)) => v.to_string(),
        Value::Integer(Some(v)) => v.to_string(),
        Value::BigInteger(Some(v)) => v.to_string(),
        Value::UnsignedInteger(Some(v)) => v.to_string(),
        Value::Text(Some(v)) => v.to_string(),
        Value::Uuid(Some(v)) => v.to_string(),
        Value::Ulid(Some(v)) => v.to_string(),
        other => format!("{other:?}"),
    }
}

fn instance_key_repr<M: Model>(model: &M) -> Option<String> {
    model_key_value(model)
        .ok()
        .map(|value| key_repr_from_value(&value))
}

fn now_microsecond_timestamp() -> Timestamp {
    let now = laravel::now().timestamp();
    let micros_nanos = (now.subsec_nanosecond() / 1_000) * 1_000;
    Timestamp::new(now.as_second(), micros_nanos).unwrap_or(now)
}

/// Hook helper to call inside [`laravel::model::Hooks::creating`]
/// (`Mattiverse\Userstamps\Listeners\Creating::handle` in PHP).
///
/// Populates `created_by` and `updated_by` on `draft` from the active userstamps actor unless
/// userstamping is disabled, `created_by` is disabled, or the column was already explicitly set to
/// a non-`None` value.
///
/// # Errors
///
/// Returns an error if the model's column names fail validation or an async custom resolver fails.
pub async fn creating<M: HasUserstamps>(draft: &mut Draft<M>) -> laravel::Result<()> {
    let active = Userstamps::is_userstamping_for::<M>();
    if !active {
        return Ok(());
    }
    let columns = M::column_config().map_err(core_err)?;
    if columns.created_by().is_none() {
        return Ok(());
    }

    let current_created = M::created_by_column()
        .and_then(|col| draft.get(col))
        .and_then(|opt| opt.as_ref())
        .cloned();
    let current_updated = M::updated_by_column()
        .and_then(|col| draft.get(col))
        .and_then(|opt| opt.as_ref())
        .cloned();

    // Skip resolver evaluation when every enabled creation stamp is already explicitly populated.
    let needs_created = current_created.is_none();
    let needs_updated = columns.updated_by().is_some() && current_updated.is_none();
    if !needs_created && !needs_updated {
        return Ok(());
    }

    let resolved = Userstamps::get_user_id::<M::UserId>().await?;
    let plan = plan_creating(
        &columns,
        true,
        current_created.as_ref(),
        current_updated.as_ref(),
        resolved.as_ref(),
    );

    // Always write explicit `None` (SQL NULL) on guest creation so non-null database defaults
    // cannot supply an unintended actor, matching `wildside/userstamps` 4.0.0.
    if let (Some(col), Some((_, value))) = (M::created_by_column(), plan.set_created_by) {
        draft.set(col, value);
    }
    if let (Some(col), Some((_, value))) = (M::updated_by_column(), plan.set_updated_by) {
        draft.set(col, value);
    }

    Ok(())
}

/// Hook helper to call inside [`laravel::model::Hooks::updating`]
/// (`Mattiverse\Userstamps\Listeners\Updating::handle` in PHP).
///
/// Updates `updated_by` on `model` from the active userstamps actor without changing `created_by`.
/// Leaves `updated_by` unchanged when no attributes changed, userstamping is disabled,
/// `updated_by` is disabled, or no user ID is resolved.
///
/// # Errors
///
/// Returns an error if the model's column names fail validation or an async custom resolver fails.
pub async fn updating<M: HasUserstamps>(model: &mut M, changes: &Changes<M>) -> laravel::Result<()> {
    if changes.is_empty() || !model.is_userstamping() {
        return Ok(());
    }
    let columns = M::column_config().map_err(core_err)?;
    if columns.updated_by().is_none() {
        return Ok(());
    }

    let resolved = Userstamps::get_user_id::<M::UserId>().await?;
    let plan = plan_updating(&columns, true, resolved.as_ref());
    if let Some((_, id)) = plan.set_updated_by {
        model.set_updated_by_value(Some(id));
    }

    Ok(())
}

/// Hook helper to call inside [`laravel::model::Hooks::deleting`]
/// (`Mattiverse\Userstamps\Listeners\Deleting::handle` in PHP).
///
/// Because Laravel for Rust 0.3's built-in `model.delete()` issues a hard SQL `DELETE`, this hook
/// validates column configuration and returns `Ok(())`. For soft deletes that stamp `deleted_by`
/// without modifying `updated_by`, call [`UserstampsModelExt::soft_delete`]; for permanent deletes
/// of soft-deleting models, call [`UserstampsModelExt::force_delete`].
///
/// # Errors
///
/// Returns an error if the model's column names fail validation.
pub async fn deleting<M: HasUserstamps>(_model: &M) -> laravel::Result<()> {
    let _ = M::column_config().map_err(core_err)?;
    Ok(())
}

/// Model-level userstamps controls, soft-delete/restore/force-delete operations, and relationship
/// lookup helpers.
///
/// Automatically implemented for every model implementing [`HasUserstamps`].
pub trait UserstampsModelExt: HasUserstamps {
    /// Returns whether this model uses soft deletes (`Userstamps::usingSoftDeletes()` in PHP).
    #[must_use]
    fn using_soft_deletes() -> bool {
        Self::USES_SOFT_DELETES
    }

    /// Returns the `created_by` column name, or `None` when disabled
    /// (`Userstamps::getCreatedByColumn()` in PHP).
    #[must_use]
    fn created_by_column_name() -> Option<&'static str> {
        Self::created_by_column().map(|c| c.name())
    }

    /// Returns the `updated_by` column name, or `None` when disabled
    /// (`Userstamps::getUpdatedByColumn()` in PHP).
    #[must_use]
    fn updated_by_column_name() -> Option<&'static str> {
        Self::updated_by_column().map(|c| c.name())
    }

    /// Returns the `deleted_by` column name, or `None` when disabled
    /// (`Userstamps::getDeletedByColumn()` in PHP).
    #[must_use]
    fn deleted_by_column_name() -> Option<&'static str> {
        Self::deleted_by_column().map(|c| c.name())
    }

    /// Returns whether automatic userstamping is currently enabled for this model instance
    /// (`Userstamps::isUserstamping()` in PHP).
    #[must_use]
    fn is_userstamping(&self) -> bool {
        match instance_key_repr(self) {
            Some(key) => {
                let conn = connection_name_for::<Self>();
                Userstamps::is_instance_userstamping::<Self>(&conn, &key)
            }
            None => Userstamps::is_userstamping_for::<Self>(),
        }
    }

    /// Temporarily disables automatic userstamping for this model instance within the current
    /// [`laravel::context::Context`] (`Userstamps::stopUserstamping()` in PHP).
    ///
    /// Stored in non-serialized context-local memory keyed by `(model type, connection, primary
    /// key)`, so it never leaks into queued jobs or across connections. For disabling userstamping
    /// across an async block (including `create()` calls before a key exists), prefer
    /// [`Userstamps::without_userstamping`] or [`Userstamps::without_userstamping_for`].
    fn stop_userstamping(&self) {
        if let Some(key) = instance_key_repr(self) {
            let conn = connection_name_for::<Self>();
            Userstamps::stop_instance::<Self>(&conn, &key);
        }
    }

    /// Re-enables automatic userstamping for this model instance within the current
    /// [`laravel::context::Context`] (`Userstamps::startUserstamping()` in PHP).
    fn start_userstamping(&self) {
        if let Some(key) = instance_key_repr(self) {
            let conn = connection_name_for::<Self>();
            Userstamps::start_instance::<Self>(&conn, &key);
        }
    }

    /// Returns `true` when `deleted_at` is set on this model.
    #[must_use]
    fn is_trashed(&self) -> bool {
        self.deleted_at_value().is_some()
    }

    /// Soft-deletes this model row, stamping `deleted_by` without modifying `updated_by`
    /// (`Model::delete()` with `SoftDeletes` + `Deleting::handle` in PHP).
    ///
    /// Guards the SQL `UPDATE` with `deleted_at IS NULL` so a concurrent or stale caller cannot
    /// overwrite an earlier deleter's `deleted_by`. Returns `Ok(true)` when the row transitioned
    /// from live to soft-deleted, or `Ok(false)` when no live row matched (leaving `self`
    /// unmodified in memory). Preserves any pre-populated non-`None` `deleted_by` already set on
    /// `self` before calling `soft_delete()`, matching PHP.
    ///
    /// # Errors
    ///
    /// Returns an error if soft deletes are not enabled on this model (`USES_SOFT_DELETES == false`
    /// or `deleted_at_column() == None`), if column names are invalid, if the resolver fails, or if
    /// the database update fails.
    fn soft_delete(&mut self) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Restores a soft-deleted model row, clearing `deleted_at` and `deleted_by` (when
    /// userstamping is active) and updating `updated_by` on save (`Model::restore()` with
    /// `Restoring::handle` + `Updating::handle` in PHP).
    ///
    /// Guards the SQL `UPDATE` with `deleted_at IS NOT NULL`. Returns `Ok(true)` when a trashed
    /// row was restored, or `Ok(false)` when the row is already live or missing (preserving
    /// `updated_by` and leaving `self` unmodified in memory).
    ///
    /// # Errors
    ///
    /// Returns an error if soft deletes are not enabled on this model, if column names are
    /// invalid, if the resolver fails, or if the database update fails.
    fn restore(&mut self) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Permanently deletes this model row from the database (`Model::forceDelete()` in PHP).
    ///
    /// When soft deletes are enabled and `deleted_by` is unset, persists `deleted_by` inside the
    /// same database transaction immediately before the SQL `DELETE` so database delete triggers
    /// observe the deleting actor, matching PHP's `Deleting::handle`. Returns `Ok(true)` when the
    /// row was deleted (retaining any in-memory `deleted_at` timestamp, matching Eloquent), or
    /// `Ok(false)` when no matching row existed (leaving `self` unmodified in memory).
    /// Uses the persisted row to decide whether to stamp. To supply an explicit actor, use
    /// [`Self::force_delete_with_actor`].
    ///
    /// # Errors
    ///
    /// Returns an error if column names are invalid, if the resolver fails, or if the database
    /// transaction fails.
    fn force_delete(&mut self) -> impl Future<Output = laravel::Result<bool>> + Send;

    /// Force-deletes the row with an explicit actor for its missing `deleted_by` stamp.
    ///
    /// Like [`Self::force_delete`], this writes a stamp only when userstamping and soft deletes
    /// are enabled and the persisted stamp is null. Prefer this method over mutating `deleted_by`
    /// in memory when supplying a per-delete override, especially on models that may carry a
    /// historical `deleted_by` from an earlier unsuppressed or suppressed restore.
    ///
    /// # Errors
    /// Returns the same database and configuration errors as [`Self::force_delete`].
    fn force_delete_with_actor(
        &mut self,
        actor: Self::UserId,
    ) -> impl Future<Output = laravel::Result<bool>> + Send {
        force_delete_row(self, Some(actor))
    }

    /// Loads the user who created this model (`$model->creator` in PHP), or `None` if
    /// `created_by` is `None` or no matching row exists.
    ///
    /// Models can also declare `#[belongs_to(foreign_key = "created_by")] pub creator:
    /// BelongsTo<Option<User>>` for eager loading via `.with(Model::creator)`.
    ///
    /// # Errors
    ///
    /// Returns an error if the database query fails.
    fn find_creator<U: Model>(&self) -> impl Future<Output = laravel::Result<Option<U>>> + Send;

    /// Loads the user who last updated this model (`$model->editor` in PHP), or `None` if
    /// `updated_by` is `None` or no matching row exists.
    ///
    /// # Errors
    ///
    /// Returns an error if the database query fails.
    fn find_editor<U: Model>(&self) -> impl Future<Output = laravel::Result<Option<U>>> + Send;

    /// Loads the user who soft-deleted this model (`$model->destroyer` in PHP), or `None` if
    /// `deleted_by` is `None` or no matching row exists.
    ///
    /// # Errors
    ///
    /// Returns an error if the database query fails.
    fn find_destroyer<U: Model>(&self) -> impl Future<Output = laravel::Result<Option<U>>> + Send;

    /// Builds a query for the creating user (`$model->creator()` in PHP).
    ///
    /// # Errors
    ///
    /// Returns an error if the user model's configured database connection cannot be resolved.
    fn creator_query<U: Model>(&self) -> laravel::Result<Builder>;

    /// Builds a query for the last updating user (`$model->editor()` in PHP).
    ///
    /// # Errors
    ///
    /// Returns an error if the user model's configured database connection cannot be resolved.
    fn editor_query<U: Model>(&self) -> laravel::Result<Builder>;

    /// Builds a query for the soft-deleting user (`$model->destroyer()` in PHP).
    ///
    /// # Errors
    ///
    /// Returns an error if the user model's configured database connection cannot be resolved.
    fn destroyer_query<U: Model>(&self) -> laravel::Result<Builder>;
}

fn user_lookup_query<U: Model, Id: StampId>(id: Option<&Id>) -> laravel::Result<Builder> {
    let cols: Vec<&'static str> = U::META.columns.iter().map(|f| f.name).collect();
    let query = table_for::<U>()?.select(cols);
    let key_col = col(U::META.key.name());
    Ok(match id {
        Some(id) => query.filter(key_col.eq(id.clone())),
        None => query.filter(db::raw!("1 = 0")),
    })
}

async fn find_user_by_id<U: Model, Id: StampId>(id: Option<&Id>) -> laravel::Result<Option<U>> {
    let Some(id) = id else {
        return Ok(None);
    };
    user_lookup_query::<U, Id>(Some(id))?.first::<U>().await
}

impl<M: HasUserstamps> UserstampsModelExt for M {
    async fn soft_delete(&mut self) -> laravel::Result<bool> {
        if !Self::USES_SOFT_DELETES {
            return Err(core_err(UserstampsError::SoftDeletesDisabled));
        }
        let deleted_at_col =
            Self::deleted_at_column().ok_or_else(|| core_err(UserstampsError::SoftDeletesDisabled))?;

        let columns = Self::column_config().map_err(core_err)?;
        let active = self.is_userstamping();
        let resolved = if active && columns.deleted_by().is_some() && self.deleted_by_value().is_none() {
            Userstamps::get_user_id::<Self::UserId>().await?
        } else {
            None
        };

        let plan = plan_deleting(&columns, active, true, self.deleted_by_value(), resolved.as_ref());

        let now = now_microsecond_timestamp();
        let mut values = Values::new().set(deleted_at_col.name(), Some(now));
        let mut next_deleted_by: Option<Self::UserId> = None;

        // Match PHP Deleting::handle: persist pre-set deleted_by or newly resolved deleted_by,
        // without firing Updating listeners so updated_by is untouched.
        if let Some((col_name, id)) = plan.set_deleted_by {
            values = values.set(col_name, Some(id.clone()));
            next_deleted_by = Some(id);
        } else if active
            && let (Some(col_name), Some(existing)) = (columns.deleted_by(), self.deleted_by_value())
        {
            values = values.set(col_name, Some(existing.clone()));
        }

        if let Some(updated_at) = Self::META.updated_at {
            values = values.set(updated_at.name, now);
        }

        let key_value = model_key_value(self)?;
        let affected = table_for::<Self>()?
            .filter(col(Self::META.key.name()).eq(key_value) & col(deleted_at_col.name()).is_null())
            .update(values)
            .await?;

        if affected == 0 {
            return Ok(false);
        }

        if let Some(id) = next_deleted_by {
            self.set_deleted_by_value(Some(id));
        }
        if let Some(updated_at) = Self::META.updated_at {
            (updated_at.set)(self, now);
        }
        self.set_deleted_at_value(Some(now));
        Ok(true)
    }

    async fn restore(&mut self) -> laravel::Result<bool> {
        if !Self::USES_SOFT_DELETES {
            return Err(core_err(UserstampsError::SoftDeletesDisabled));
        }
        let deleted_at_col =
            Self::deleted_at_column().ok_or_else(|| core_err(UserstampsError::SoftDeletesDisabled))?;

        let columns = Self::column_config().map_err(core_err)?;
        let active = self.is_userstamping();
        let resolved = if active && columns.updated_by().is_some() {
            Userstamps::get_user_id::<Self::UserId>().await?
        } else {
            None
        };

        let plan = plan_restoring(&columns, active, true, resolved.as_ref());
        let mut values = Values::new().set(deleted_at_col.name(), None::<Timestamp>);
        let clear_deleted = plan.clear_deleted_by.is_some();
        let mut next_updated_by: Option<Self::UserId> = None;

        if let Some(col_name) = plan.clear_deleted_by {
            values = values.set(col_name, Option::<Self::UserId>::None);
        }
        if let Some((col_name, id)) = plan.set_updated_by {
            values = values.set(col_name, Some(id.clone()));
            next_updated_by = Some(id);
        }

        let updated_at_now = if let Some(stamp) = Self::META.updated_at {
            let now = now_microsecond_timestamp();
            values = values.set(stamp.name, now);
            Some((stamp, now))
        } else {
            None
        };

        let key_value = model_key_value(self)?;
        let affected = table_for::<Self>()?
            .filter(col(Self::META.key.name()).eq(key_value) & !col(deleted_at_col.name()).is_null())
            .update(values)
            .await?;

        if affected == 0 {
            return Ok(false);
        }

        if clear_deleted {
            self.set_deleted_by_value(None);
        }
        if let Some(id) = next_updated_by {
            self.set_updated_by_value(Some(id));
        }
        if let Some((stamp, now)) = updated_at_now {
            (stamp.set)(self, now);
        }
        self.set_deleted_at_value(None);
        Ok(true)
    }

    async fn force_delete(&mut self) -> laravel::Result<bool> {
        force_delete_row(self, None).await
    }

    async fn find_creator<U: Model>(&self) -> laravel::Result<Option<U>> {
        find_user_by_id::<U, Self::UserId>(self.created_by_value()).await
    }

    async fn find_editor<U: Model>(&self) -> laravel::Result<Option<U>> {
        find_user_by_id::<U, Self::UserId>(self.updated_by_value()).await
    }

    async fn find_destroyer<U: Model>(&self) -> laravel::Result<Option<U>> {
        find_user_by_id::<U, Self::UserId>(self.deleted_by_value()).await
    }

    fn creator_query<U: Model>(&self) -> laravel::Result<Builder> {
        user_lookup_query::<U, Self::UserId>(self.created_by_value())
    }

    fn editor_query<U: Model>(&self) -> laravel::Result<Builder> {
        user_lookup_query::<U, Self::UserId>(self.updated_by_value())
    }

    fn destroyer_query<U: Model>(&self) -> laravel::Result<Builder> {
        user_lookup_query::<U, Self::UserId>(self.deleted_by_value())
    }
}

async fn force_delete_row<M: HasUserstamps>(
    model: &mut M,
    explicit_actor: Option<M::UserId>,
) -> laravel::Result<bool> {
    let columns = M::column_config().map_err(core_err)?;
    let pre_delete_stamp = if M::USES_SOFT_DELETES
        && model.is_userstamping()
        && columns.deleted_by().is_some()
        && let Some(column) = M::deleted_by_column()
    {
        // Preserve the 0.1.0 contract: an explicit `deleted_by` on a live (non-trashed) model
        // acts as a per-delete override when the persisted stamp is null, while a trashed copy
        // ignores its stale pre-restore in-memory `deleted_by` and resolves the current actor.
        // Callers can always pass an unambiguous override via `force_delete_with_actor`.
        let actor = match explicit_actor {
            Some(actor) => Some(actor),
            None if !model.is_trashed() && model.deleted_by_value().is_some() => {
                model.deleted_by_value().cloned()
            }
            None => Userstamps::get_user_id::<M::UserId>().await?,
        };
        actor.map(|id| (column.name(), id))
    } else {
        None
    };

    let key_value = model_key_value(model)?;
    let key_repr = key_repr_from_value(&key_value);
    let conn_name = connection_name_for::<M>();
    let conn = connection_for::<M>()?;
    let key_col_name = M::META.key.name();
    let stamp_for_tx = pre_delete_stamp.clone();

    let (stamped, deleted): (u64, u64) = conn
        .transaction(async move |_| {
            let stamped = if let Some((del_col, id)) = stamp_for_tx {
                table_for::<M>()?
                    .filter(col(key_col_name).eq(key_value.clone()) & col(del_col).is_null())
                    .update(Values::new().set(del_col, Some(id)))
                    .await?
            } else {
                0
            };
            let deleted = table_for::<M>()?
                .filter(col(key_col_name).eq(key_value))
                .delete()
                .await?;
            Ok((stamped, deleted))
        })
        .await?;

    if deleted == 0 {
        return Ok(false);
    }

    // Only update in-memory `deleted_by` when the conditional stamp UPDATE actually wrote it.
    if stamped > 0
        && let Some((_, id)) = pre_delete_stamp
    {
        model.set_deleted_by_value(Some(id));
    }
    // Retain in-memory `deleted_at` after force_delete, matching Eloquent's `forceDelete()`.
    Userstamps::start_instance::<M>(&conn_name, &key_repr);
    Ok(true)
}

/// Query-builder extension adding soft-delete scopes and bulk userstamped writes to
/// [`laravel::db::Builder<M>`].
///
/// Mirrors PHP's `Mattiverse\Userstamps\UserstampsScope` (`updateWithUserstamps` and
/// `deleteWithUserstamps`) plus soft-delete query scopes (`without_trashed`, `only_trashed`).
pub trait UserstampsQueryExt<M: HasUserstamps>: Sized {
    /// Excludes soft-deleted rows (`WHERE deleted_at IS NULL`) when `M` defines a `deleted_at`
    /// column.
    #[must_use]
    fn without_trashed(self) -> Self;

    /// Restricts the query to soft-deleted rows (`WHERE deleted_at IS NOT NULL`) when `M` defines
    /// a `deleted_at` column.
    #[must_use]
    fn only_trashed(self) -> Self;

    /// Bulk-updates matching rows while stamping `updated_by` from the active userstamps actor
    /// (`Builder::updateWithUserstamps($values)` in PHP).
    ///
    /// Leaves `updated_by` untouched when userstamping is stopped, `updated_by` is disabled, or no
    /// user ID is resolved.
    ///
    /// # Errors
    ///
    /// Returns an error if column names fail validation, an async resolver fails, or the database
    /// update fails.
    fn update_with_userstamps(&self, values: Values) -> impl Future<Output = laravel::Result<u64>> + Send;

    /// Bulk-deletes matching rows while stamping `deleted_by` without modifying `updated_by`
    /// (`Builder::deleteWithUserstamps()` in PHP).
    ///
    /// Applies directly to the rows matched by `self` (chain `.without_trashed()` to limit to live
    /// rows, `.only_trashed()` to target trashed rows, or leave unfiltered for `withTrashed()`
    /// behaviour).
    ///
    /// - On soft-deleting models (`USES_SOFT_DELETES == true`), sets `deleted_at = now` and (when
    ///   userstamping is active, `deleted_by` is enabled, and a user ID is resolved) `deleted_by`
    ///   without changing `updated_by`.
    /// - On hard-deleting models (`USES_SOFT_DELETES == false`), stamps `deleted_by` inside the
    ///   same transaction before issuing the SQL `DELETE` whenever a `deleted_by` column is
    ///   configured and an actor is resolved (so delete triggers see `deleted_by`, matching PHP),
    ///   then deletes the matching rows.
    ///
    /// # Errors
    ///
    /// Returns an error if column names fail validation, an async resolver fails, or the database
    /// query fails.
    fn delete_with_userstamps(&self) -> impl Future<Output = laravel::Result<u64>> + Send;
}

impl<M: HasUserstamps> UserstampsQueryExt<M> for Builder<M> {
    fn without_trashed(self) -> Self {
        match M::deleted_at_column() {
            Some(col) => self.filter(col.is_null()),
            None => self,
        }
    }

    fn only_trashed(self) -> Self {
        match M::deleted_at_column() {
            Some(col) => self.filter(!col.is_null()),
            None => self,
        }
    }

    async fn update_with_userstamps(&self, mut values: Values) -> laravel::Result<u64> {
        let columns = M::column_config().map_err(core_err)?;
        let active = Userstamps::is_userstamping_for::<M>();
        let resolved = if active && columns.updated_by().is_some() {
            Userstamps::get_user_id::<M::UserId>().await?
        } else {
            None
        };

        if let Some((col_name, id)) = plan_bulk_update(&columns, active, resolved.as_ref()) {
            values = values.set(col_name, Some(id));
        }

        self.update_values(values).await
    }

    async fn delete_with_userstamps(&self) -> laravel::Result<u64> {
        let columns = M::column_config().map_err(core_err)?;
        let active = Userstamps::is_userstamping_for::<M>();
        let resolved = if active && columns.deleted_by().is_some() {
            Userstamps::get_user_id::<M::UserId>().await?
        } else {
            None
        };
        let deleted_stamp = plan_bulk_delete(&columns, active, resolved.as_ref());

        if !M::USES_SOFT_DELETES {
            let Some((col_name, actor)) = deleted_stamp else {
                return self.delete().await;
            };
            let compiled = self.to_sql()?;
            if let Some(reason) = unsupported_model_delete_reason(compiled.text()) {
                // Reject unions/derived sources and un-wrapped `HAVING` up front without ever
                // delegating to an unstamped `self.delete()`.
                return Err(laravel::Error::from(UnsupportedBulkDeleteQuery(reason)));
            }
            let (conn, tx_matches_builder) = connection_for_builder(self)?;
            return conn
                .transaction(async |tx| {
                    let key = M::META.key;
                    let qualified_key = col(format!("{}.{}", M::META.table, key.name()));
                    let key_query = self.clone().select_column(qualified_key.clone());
                    let mut keys = if tx.driver() == db::Driver::Sqlite {
                        key_query
                            .use_write_connection()
                            .pluck::<M::Key>(qualified_key)
                            .await?
                    } else {
                        let compiled_key = key_query.to_sql()?;
                        match plan_locking_key_strategy(tx.driver(), compiled_key.text(), tx_matches_builder)
                        {
                            LockingKeyStrategy::Direct => {
                                key_query.lock_for_update().pluck::<M::Key>(qualified_key).await?
                            }
                            LockingKeyStrategy::RewrittenDirect(locking_sql) => {
                                // Single direct locking read with `DISTINCT` / parameter-free
                                // `GROUP BY` / prior lock clauses stripped, keeping MySQL
                                // `REPEATABLE READ` on a current locking read without a subquery.
                                let mut query = tx.query(db::AssertSqlSafe(locking_sql));
                                for value in compiled_key.bindings() {
                                    query = query.bind(value.clone());
                                }
                                let rows = query.select().await?;
                                rows.iter()
                                    .map(|row| row.try_get::<M::Key>(0))
                                    .collect::<laravel::Result<Vec<M::Key>>>()?
                            }
                            LockingKeyStrategy::DerivedSubquery => {
                                // Mirror `laravel::model::Builder::delete()`'s `single_table`
                                // double-wrapped derived table: locks only base rows of `M` (so
                                // PostgreSQL `LEFT JOIN` and `DISTINCT` + pagination work) and
                                // avoids MySQL/MariaDB error 1235 (`LIMIT & IN subquery`).
                                let inner = self
                                    .clone()
                                    .select_column(qualified_key.clone())
                                    .select([qualified_key.clone().alias("userstamps_key")]);
                                let compiled_inner = inner.to_sql()?;
                                if let Some(inner_no_lock) = strip_trailing_lock_clause(compiled_inner.text()) {
                                    if !tx_matches_builder {
                                        return Err(laravel::Error::from(UnsupportedBulkDeleteQuery(
                                            "cannot strip an inner row lock from a derived bulk-delete query on an unresolvable connection override",
                                        )));
                                    }
                                    // Strip any caller-attached lock from the inner derived table
                                    // (PostgreSQL rejects `DISTINCT ... FOR UPDATE` inside a
                                    // derived table) and lock only the outer base-table rows.
                                    let locking_sql = build_derived_subquery_lock_sql(
                                        tx.driver(),
                                        M::META.table,
                                        key.name(),
                                        inner_no_lock,
                                    )?;
                                    let mut query = tx.query(db::AssertSqlSafe(locking_sql));
                                    for value in compiled_inner.bindings() {
                                        query = query.bind(value.clone());
                                    }
                                    let rows = query.select().await?;
                                    rows.iter()
                                        .map(|row| row.try_get::<M::Key>(0))
                                        .collect::<laravel::Result<Vec<M::Key>>>()?
                                } else {
                                    let derived = db::table(db::sub(inner, "userstamps_keys"))
                                        .select(["userstamps_key"]);
                                    let mut lock_q = laravel::model::__query::<M>();
                                    lock_q.on = self.on.clone();
                                    lock_q
                                        .filter(key.is_in(derived))
                                        .lock_for_update()
                                        .pluck(key)
                                        .await?
                                }
                            }
                        }
                    };
                    let mut seen = HashSet::with_capacity(keys.len());
                    keys.retain(|key| seen.insert(key.clone()));
                    let mut deleted = 0;
                    // Bound the bindings per statement, including on SQLite builds with a low limit.
                    for batch in keys.chunks(500) {
                        let mut target = laravel::model::__query::<M>();
                        target.on = self.on.clone();
                        let target = target.filter(key.is_in(batch.to_vec()));
                        if tx.driver() == db::Driver::Sqlite && tx_matches_builder {
                            target
                                .update_values(Values::new().set(col_name, Some(actor.clone())))
                                .await?;
                            deleted += sqlite_delete_returning_count::<M>(tx, &target).await?;
                        } else if tx.driver() == db::Driver::Sqlite {
                            let before_count = target.count().await?;
                            target
                                .update_values(Values::new().set(col_name, Some(actor.clone())))
                                .await?;
                            let _ = target.delete().await?;
                            let after_count = target.count().await?;
                            deleted += before_count.saturating_sub(after_count);
                        } else {
                            target
                                .update_values(Values::new().set(col_name, Some(actor.clone())))
                                .await?;
                            deleted += target.delete().await?;
                        }
                    }
                    Ok(deleted)
                })
                .await;
        }

        let Some(deleted_at_col) = M::deleted_at_column() else {
            return Err(core_err(UserstampsError::SoftDeletesDisabled));
        };

        let now = now_microsecond_timestamp();
        let mut values = Values::new().set(deleted_at_col.name(), Some(now));
        if let Some((col_name, id)) = deleted_stamp {
            values = values.set(col_name, Some(id));
        }

        self.update_values(values).await
    }
}

/// Deletes the keys targeted by `target` from `M`'s table on SQLite using `DELETE ... RETURNING 1`
/// so the count reflects rows directly deleted by this statement (excluding `AFTER DELETE` trigger
/// writes, `AFTER DELETE` reinserts of the same key, and rows skipped by `BEFORE DELETE
/// RAISE(IGNORE)`).
async fn sqlite_delete_returning_count<M: Model>(
    tx: &mut db::Transaction<'_>,
    target: &Builder<M>,
) -> laravel::Result<u64> {
    let compiled = target.to_sql()?;
    let bindings = compiled.bindings();
    if bindings.is_empty() {
        return Ok(0);
    }
    let table = quote_driver_table(db::Driver::Sqlite, M::META.table)?;
    let key_col = quote_driver_ident(db::Driver::Sqlite, M::META.key.name())?;
    let placeholders = vec!["?"; bindings.len()].join(", ");
    let sql = format!("DELETE FROM {table} WHERE {key_col} IN ({placeholders}) RETURNING 1");
    let mut query = tx.query(db::AssertSqlSafe(sql));
    for value in bindings {
        query = query.bind(value.clone());
    }
    let rows = query.delete_returning_all().await?;
    Ok(u64::try_from(rows.len()).unwrap_or(u64::MAX))
}

/// Resolves the database connection targeted by `builder` (including `.connection(...)` overrides)
/// and reports whether the returned connection is guaranteed to match `builder.on`.
fn connection_for_builder<M: Model>(builder: &Builder<M>) -> laravel::Result<(db::Connection, bool)> {
    let debug = format!("{:?}", builder.on);
    if debug == "Default" {
        return Ok((db::default_connection()?, true));
    }
    if let Some(name) = parse_debug_on_named(&debug) {
        return Ok((db::connection(&name)?, true));
    }
    Ok((connection_for::<M>()?, false))
}

fn parse_debug_on_named(debug: &str) -> Option<String> {
    let inner = debug.strip_prefix("Named(\"")?.strip_suffix("\")")?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            'u' => {
                if chars.next()? != '{' {
                    return None;
                }
                let mut hex = String::new();
                loop {
                    let c = chars.next()?;
                    if c == '}' {
                        break;
                    }
                    hex.push(c);
                }
                let code = u32::from_str_radix(&hex, 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

#[derive(Debug, PartialEq, Eq)]
enum TopLevelSqlToken {
    Word(String, usize),
    LParen(usize),
}

#[derive(Debug, PartialEq, Eq)]
enum LockingKeyStrategy {
    Direct,
    RewrittenDirect(String),
    DerivedSubquery,
}

#[derive(Debug)]
struct UnsupportedBulkDeleteQuery(&'static str);

impl fmt::Display for UnsupportedBulkDeleteQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for UnsupportedBulkDeleteQuery {}

/// Returns an error reason when `Builder<M>::delete()` rejects this compiled `SELECT` statement
/// (unions/derived `FROM (...)` sources, or `HAVING` without a join, order, limit, offset, or
/// `WHERE` subquery that triggers Laravel's `single_table` wrapper).
fn unsupported_model_delete_reason(sql: &str) -> Option<&'static str> {
    let tokens = top_level_sql_tokens(sql);
    let has_derived_from = tokens.windows(2).any(|pair| {
        matches!(
            (&pair[0], &pair[1]),
            (TopLevelSqlToken::Word(w, _), TopLevelSqlToken::LParen(_)) if w == "from"
        )
    });
    let has_set_op = tokens.iter().any(|tok| {
        matches!(
            tok,
            TopLevelSqlToken::Word(w, _) if matches!(w.as_str(), "union" | "intersect" | "except")
        )
    });
    if has_derived_from || has_set_op {
        return Some("`delete` needs a table, not a subquery, a union, or raw SQL");
    }
    let has_having = tokens
        .iter()
        .any(|tok| matches!(tok, TopLevelSqlToken::Word(w, _) if w == "having"));
    if !has_having {
        return None;
    }
    let has_join = tokens
        .iter()
        .any(|tok| matches!(tok, TopLevelSqlToken::Word(w, _) if w == "join"));
    let has_pagination_or_order = tokens
        .iter()
        .any(|tok| matches!(tok, TopLevelSqlToken::Word(w, _) if matches!(w.as_str(), "limit" | "offset")))
        || tokens.windows(2).any(|pair| {
            matches!(
                (&pair[0], &pair[1]),
                (TopLevelSqlToken::Word(a, _), TopLevelSqlToken::Word(b, _)) if a == "order" && b == "by"
            )
        });
    let has_where_subquery = sql_has_where_subquery(sql, &tokens);
    if has_join || has_pagination_or_order || has_where_subquery {
        None
    } else {
        Some("`delete` can't use `having`; filter with a subquery instead")
    }
}

/// Returns whether the top-level `WHERE` clause in `sql` contains a parenthesized `SELECT`
/// subquery (matching `Condition::has_subquery` in `laravel::model::update::single_table`).
fn sql_has_where_subquery(sql: &str, tokens: &[TopLevelSqlToken]) -> bool {
    let Some(where_pos) = tokens.iter().find_map(|tok| match tok {
        TopLevelSqlToken::Word(w, pos) if w == "where" => Some(*pos),
        _ => None,
    }) else {
        return false;
    };
    let where_end = tokens
        .iter()
        .find_map(|tok| match tok {
            TopLevelSqlToken::Word(w, pos)
                if *pos > where_pos
                    && matches!(
                        w.as_str(),
                        "group" | "having" | "order" | "limit" | "offset" | "for" | "lock"
                    ) =>
            {
                Some(*pos)
            }
            _ => None,
        })
        .unwrap_or(sql.len());
    let where_slice = &sql[where_pos..where_end];
    let mut chars = where_slice.chars().peekable();
    let mut depth: usize = 0;
    let mut word = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' | '"' | '`' => {
                word.clear();
                let quote = ch;
                while let Some(next) = chars.next() {
                    if next == quote {
                        if chars.peek() == Some(&quote) {
                            let _ = chars.next();
                            continue;
                        }
                        break;
                    }
                }
            }
            '(' => {
                word.clear();
                depth = depth.saturating_add(1);
            }
            ')' => {
                if depth > 0 && word == "select" {
                    return true;
                }
                word.clear();
                depth = depth.saturating_sub(1);
            }
            c if depth > 0 && (c.is_ascii_alphanumeric() || c == '_') => {
                word.push(c.to_ascii_lowercase());
            }
            _ => {
                if depth > 0 && word == "select" {
                    return true;
                }
                word.clear();
            }
        }
    }
    false
}

/// Conservatively reports whether a SQL fragment might contain a `?` or `$N` bind placeholder.
///
/// Scans raw characters without trying to parse dialect-specific string escapes (such as MySQL
/// `\'` or PostgreSQL dollar-quoting), failing closed toward keeping the clause intact in a
/// derived subquery so stripping `GROUP BY` can never leave an unbound parameter behind.
fn sql_fragment_has_placeholder(fragment: &str) -> bool {
    let mut chars = fragment.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '?' => return true,
            '$' if chars.peek().is_some_and(char::is_ascii_digit) => return true,
            _ => {}
        }
    }
    false
}

/// Strips a trailing top-level row-locking clause (`FOR UPDATE`, `FOR SHARE`, `FOR NO KEY UPDATE`,
/// `FOR KEY SHARE`, or `LOCK IN SHARE MODE`) from `sql`, returning `None` if no such clause is
/// present.
fn strip_trailing_lock_clause(sql: &str) -> Option<&str> {
    let tokens = top_level_sql_tokens(sql);
    let lock_pos = tokens.windows(2).find_map(|pair| match (&pair[0], &pair[1]) {
        (TopLevelSqlToken::Word(a, pos), TopLevelSqlToken::Word(b, _))
            if (a == "for" && matches!(b.as_str(), "update" | "share" | "no" | "key"))
                || (a == "lock" && b == "in") =>
        {
            Some(*pos)
        }
        _ => None,
    })?;
    Some(sql[..lock_pos].trim_end())
}

fn quote_driver_ident(driver: db::Driver, name: &str) -> laravel::Result<String> {
    laravel_rust_userstamps_core::validate_column_name(name).map_err(core_err)?;
    Ok(match driver {
        db::Driver::MySql | db::Driver::MariaDb => format!("`{name}`"),
        db::Driver::Postgres | db::Driver::Sqlite => format!("\"{name}\""),
    })
}

/// Quotes an unqualified (`events`) or schema-qualified (`audit.events`) model table name using
/// `driver`'s identifier quoting rules.
fn quote_driver_table(driver: db::Driver, table: &str) -> laravel::Result<String> {
    let parts = table
        .split('.')
        .map(|segment| quote_driver_ident(driver, segment))
        .collect::<laravel::Result<Vec<_>>>()?;
    Ok(parts.join("."))
}

fn build_derived_subquery_lock_sql(
    driver: db::Driver,
    table: &str,
    key_col: &str,
    inner_sql: &str,
) -> laravel::Result<String> {
    let q_table = quote_driver_table(driver, table)?;
    let q_key = quote_driver_ident(driver, key_col)?;
    let q_alias = quote_driver_ident(driver, "userstamps_key")?;
    let q_derived = quote_driver_ident(driver, "userstamps_keys")?;
    Ok(format!(
        "select {q_key} from {q_table} where {q_key} in (select {q_alias} from ({inner_sql}) as {q_derived}) for update"
    ))
}

/// Chooses the row-locking key-selection strategy for PostgreSQL, MySQL, and MariaDB.
fn plan_locking_key_strategy(driver: db::Driver, sql: &str, tx_matches_builder: bool) -> LockingKeyStrategy {
    let tokens = top_level_sql_tokens(sql);
    let has_join_or_having = tokens
        .iter()
        .any(|tok| matches!(tok, TopLevelSqlToken::Word(w, _) if matches!(w.as_str(), "join" | "having")));
    if has_join_or_having {
        // Isolate FOR UPDATE on the base model table (so PostgreSQL LEFT JOIN does not try to
        // lock the nullable side, HAVING stays inside the derived table, and MySQL avoids error
        // 1235 when pagination is also present).
        return LockingKeyStrategy::DerivedSubquery;
    }

    let has_pagination_or_order = tokens
        .iter()
        .any(|tok| matches!(tok, TopLevelSqlToken::Word(w, _) if matches!(w.as_str(), "limit" | "offset")))
        || tokens.windows(2).any(|pair| {
            matches!(
                (&pair[0], &pair[1]),
                (TopLevelSqlToken::Word(a, _), TopLevelSqlToken::Word(b, _)) if a == "order" && b == "by"
            )
        });
    let has_distinct = matches!(
        tokens.as_slice(),
        [TopLevelSqlToken::Word(a, _), TopLevelSqlToken::Word(b, _), ..]
            if a == "select" && b == "distinct"
    );
    let has_group_by = tokens.windows(2).any(|pair| {
        matches!(
            (&pair[0], &pair[1]),
            (TopLevelSqlToken::Word(a, _), TopLevelSqlToken::Word(b, _)) if a == "group" && b == "by"
        )
    });

    if !has_pagination_or_order
        && tx_matches_builder
        && let Some(rewritten) = rewrite_locking_key_select(sql, &tokens, has_distinct)
    {
        return LockingKeyStrategy::RewrittenDirect(rewritten);
    }

    if has_group_by || (driver == db::Driver::Postgres && has_distinct) {
        return LockingKeyStrategy::DerivedSubquery;
    }

    LockingKeyStrategy::Direct
}

/// Rewrites a single-table, unpaginated compiled `SELECT` that carries `DISTINCT`, parameter-free
/// top-level `GROUP BY`, or a prior locking clause (`FOR ...` / `LOCK IN SHARE MODE`) into a
/// direct `SELECT ... FOR UPDATE` statement with the same bound parameters.
///
/// Returns `None` if stripping `GROUP BY` would drop a bind placeholder (the caller then routes
/// through `DerivedSubquery` so placeholders stay intact).
fn rewrite_locking_key_select(sql: &str, tokens: &[TopLevelSqlToken], has_distinct: bool) -> Option<String> {
    let truncate_at = tokens.windows(2).find_map(|pair| match (&pair[0], &pair[1]) {
        (TopLevelSqlToken::Word(a, pos), TopLevelSqlToken::Word(b, _))
            if (a == "group" && b == "by")
                || (a == "for" && matches!(b.as_str(), "update" | "share" | "no" | "key"))
                || (a == "lock" && b == "in") =>
        {
            Some(*pos)
        }
        _ => None,
    });

    if !has_distinct && truncate_at.is_none() {
        return None;
    }

    if let Some(pos) = truncate_at
        && sql_fragment_has_placeholder(&sql[pos..])
    {
        return None;
    }

    let trimmed = truncate_at.map_or(sql, |pos| &sql[..pos]).trim_end();
    let without_distinct = if has_distinct {
        let rest = trimmed
            .strip_prefix("select distinct ")
            .or_else(|| trimmed.strip_prefix("SELECT DISTINCT "))
            .unwrap_or(trimmed);
        format!("select {rest}")
    } else {
        trimmed.to_owned()
    };
    Some(format!("{without_distinct} for update"))
}

fn top_level_sql_tokens(sql: &str) -> Vec<TopLevelSqlToken> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut current_start = 0usize;
    let mut chars = sql.char_indices().peekable();
    let mut depth: usize = 0;

    let flush = |current: &mut String, start: usize, tokens: &mut Vec<TopLevelSqlToken>| {
        if !current.is_empty() {
            tokens.push(TopLevelSqlToken::Word(std::mem::take(current), start));
        }
    };

    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\'' | '"' | '`' => {
                flush(&mut current, current_start, &mut tokens);
                let quote = ch;
                while let Some((_, next)) = chars.next() {
                    if next == quote {
                        if chars.peek().is_some_and(|(_, c)| *c == quote) {
                            let _ = chars.next();
                            continue;
                        }
                        break;
                    }
                }
            }
            '(' => {
                flush(&mut current, current_start, &mut tokens);
                if depth == 0 {
                    tokens.push(TopLevelSqlToken::LParen(idx));
                }
                depth = depth.saturating_add(1);
            }
            ')' => {
                flush(&mut current, current_start, &mut tokens);
                depth = depth.saturating_sub(1);
            }
            c if depth == 0 && (c.is_ascii_alphanumeric() || c == '_') => {
                if current.is_empty() {
                    current_start = idx;
                }
                current.push(c.to_ascii_lowercase());
            }
            _ => {
                flush(&mut current, current_start, &mut tokens);
            }
        }
    }
    flush(&mut current, current_start, &mut tokens);
    tokens
}

/// Implements [`laravel::model::Hooks`] for a [`HasUserstamps`] model by delegating `creating`,
/// `updating`, and `deleting` to [`creating`], [`updating`], and [`deleting`].
///
/// Use this macro when a model needs no other lifecycle hook logic. If your model has custom hook
/// logic alongside userstamps, implement `laravel::model::Hooks` manually and call
/// `laravel_rust_userstamps::creating(draft).await?` and
/// `laravel_rust_userstamps::updating(self, changes).await?`.
#[macro_export]
macro_rules! userstamps_hooks {
    ($model:ty) => {
        impl ::laravel::model::Hooks for $model {
            async fn creating(draft: &mut ::laravel::model::Draft<Self>) -> ::laravel::Result<()> {
                $crate::creating(draft).await
            }

            async fn updating(&mut self, changes: &::laravel::model::Changes<Self>) -> ::laravel::Result<()> {
                $crate::updating(self, changes).await
            }

            async fn deleting(&self) -> ::laravel::Result<()> {
                $crate::deleting(self).await
            }
        }
    };
}

/// Implements [`HasUserstamps`] (and [`laravel::model::Hooks`]) for a `#[model(hooks)]` struct.
///
/// # Forms
///
/// Standard model with default `created_by` and `updated_by` fields (no soft deletes):
///
/// ```ignore
/// laravel_rust_userstamps::impl_userstamps!(Post, user_id = i64);
/// ```
///
/// Soft-deleting model with default `created_by`, `updated_by`, `deleted_by`, and `deleted_at`:
///
/// ```ignore
/// laravel_rust_userstamps::impl_userstamps!(Post, user_id = i64, soft_deletes);
/// ```
///
/// Custom column field names (pass `none` to disable any stamp column):
///
/// ```ignore
/// laravel_rust_userstamps::impl_userstamps!(
///     Article,
///     user_id = i64,
///     created_by = alt_created_by,
///     updated_by = alt_updated_by,
///     deleted_by = alt_deleted_by,
///     deleted_at = deleted_at,
/// );
/// ```
#[macro_export]
macro_rules! impl_userstamps {
    ($model:ident, user_id = $uid:ty $(,)?) => {
        $crate::impl_userstamps!(
            $model,
            user_id = $uid,
            created_by = created_by,
            updated_by = updated_by,
            deleted_by = none,
            deleted_at = none,
        );
    };
    ($model:ident, user_id = $uid:ty, soft_deletes $(,)?) => {
        $crate::impl_userstamps!(
            $model,
            user_id = $uid,
            created_by = created_by,
            updated_by = updated_by,
            deleted_by = deleted_by,
            deleted_at = deleted_at,
        );
    };
    (
        $model:ident,
        user_id = $uid:ty,
        created_by = $created:tt,
        updated_by = $updated:tt,
        deleted_by = $deleted:tt,
        deleted_at = $deleted_at:tt $(,)?
    ) => {
        impl $crate::HasUserstamps for $model {
            type UserId = $uid;

            const USES_SOFT_DELETES: bool = $crate::__impl_userstamps_is_some!($deleted_at);

            fn created_by_column()
            -> ::core::option::Option<::laravel::model::Column<Self, ::core::option::Option<Self::UserId>>>
            {
                $crate::__impl_userstamps_col!($model, $created)
            }

            fn updated_by_column()
            -> ::core::option::Option<::laravel::model::Column<Self, ::core::option::Option<Self::UserId>>>
            {
                $crate::__impl_userstamps_col!($model, $updated)
            }

            fn deleted_by_column()
            -> ::core::option::Option<::laravel::model::Column<Self, ::core::option::Option<Self::UserId>>>
            {
                $crate::__impl_userstamps_col!($model, $deleted)
            }

            fn deleted_at_column() -> ::core::option::Option<
                ::laravel::model::Column<Self, ::core::option::Option<::laravel::time::Timestamp>>,
            > {
                $crate::__impl_userstamps_col!($model, $deleted_at)
            }

            fn created_by_value(&self) -> ::core::option::Option<&Self::UserId> {
                $crate::__impl_userstamps_get!(self, $created)
            }

            fn set_created_by_value(&mut self, value: ::core::option::Option<Self::UserId>) {
                $crate::__impl_userstamps_set!(self, $created, value);
            }

            fn updated_by_value(&self) -> ::core::option::Option<&Self::UserId> {
                $crate::__impl_userstamps_get!(self, $updated)
            }

            fn set_updated_by_value(&mut self, value: ::core::option::Option<Self::UserId>) {
                $crate::__impl_userstamps_set!(self, $updated, value);
            }

            fn deleted_by_value(&self) -> ::core::option::Option<&Self::UserId> {
                $crate::__impl_userstamps_get!(self, $deleted)
            }

            fn set_deleted_by_value(&mut self, value: ::core::option::Option<Self::UserId>) {
                $crate::__impl_userstamps_set!(self, $deleted, value);
            }

            fn deleted_at_value(&self) -> ::core::option::Option<::laravel::time::Timestamp> {
                $crate::__impl_userstamps_get_copy!(self, $deleted_at)
            }

            fn set_deleted_at_value(&mut self, value: ::core::option::Option<::laravel::time::Timestamp>) {
                $crate::__impl_userstamps_set!(self, $deleted_at, value);
            }
        }

        $crate::userstamps_hooks!($model);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __impl_userstamps_is_some {
    (none) => {
        false
    };
    ($field:ident) => {
        true
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __impl_userstamps_col {
    ($model:ident, none) => {
        ::core::option::Option::None
    };
    ($model:ident, $field:ident) => {
        ::core::option::Option::Some($model::$field)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __impl_userstamps_get {
    ($self:ident, none) => {
        ::core::option::Option::None
    };
    ($self:ident, $field:ident) => {
        $self.$field.as_ref()
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __impl_userstamps_get_copy {
    ($self:ident, none) => {
        ::core::option::Option::None
    };
    ($self:ident, $field:ident) => {
        $self.$field
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __impl_userstamps_set {
    ($self:ident, none, $value:ident) => {
        let _ = $value;
    };
    ($self:ident, $field:ident, $value:ident) => {
        $self.$field = $value;
    };
}

#[cfg(test)]
mod bulk_delete_helper_tests {
    use super::{
        LockingKeyStrategy, build_derived_subquery_lock_sql, parse_debug_on_named, plan_locking_key_strategy,
        strip_trailing_lock_clause, unsupported_model_delete_reason,
    };
    use laravel::db::Driver;

    #[test]
    fn parse_debug_on_named_handles_plain_and_escaped_names() {
        assert_eq!(parse_debug_on_named("Default"), None);
        assert_eq!(
            parse_debug_on_named("Named(\"secondary\")"),
            Some("secondary".to_owned())
        );
        assert_eq!(
            parse_debug_on_named(r#"Named("a\"b\\c\n\u{e9}")"#),
            Some("a\"b\\c\n\u{e9}".to_owned())
        );
        assert_eq!(parse_debug_on_named("Connection(foo)"), None);
    }

    #[test]
    fn unsupported_model_delete_reason_matches_laravel_model_delete_rules() {
        assert!(unsupported_model_delete_reason(r#"select * from "foos" where "foos"."bar" = $1"#).is_none());
        assert!(
            unsupported_model_delete_reason(
                r#"select * from "foos" left join "users" on "users"."id" = "foos"."created_by""#
            )
            .is_none()
        );
        assert!(
            unsupported_model_delete_reason(
                r#"select * from "foos" order by "foos"."id" asc limit 1 offset 1"#
            )
            .is_none()
        );
        assert!(
            unsupported_model_delete_reason(
                r#"select * from "foos" where "foos"."id" in ((select "id" from "foos") union (select "id" from "foos"))"#
            )
            .is_none()
        );
        assert!(
            unsupported_model_delete_reason(r#"select * from "union" where "having" = 'except'"#).is_none()
        );
        assert!(
            unsupported_model_delete_reason(
                r#"select * from "foos" group by "foos"."id" having count(*) > 0 order by "foos"."id" asc"#
            )
            .is_none()
        );
        assert!(
            unsupported_model_delete_reason(
                r#"select * from "foos" where "foos"."id" in (select "id" from "foos") group by "foos"."id" having count(*) > 0"#
            )
            .is_none()
        );

        assert!(
            unsupported_model_delete_reason(
                r#"select * from "foos" group by "foos"."id" having count(*) > 0"#
            )
            .is_some()
        );
        assert!(
            unsupported_model_delete_reason(r#"(select * from "foos") union (select * from "foos")"#)
                .is_some()
        );
        assert!(
            unsupported_model_delete_reason(
                r#"select * from ((select * from "foos") union (select * from "foos")) as "union_0" where "bar" = $1"#
            )
            .is_some()
        );
    }

    #[test]
    fn plan_locking_key_strategy_avoids_subqueries_and_handles_joins_params_and_inner_locks() {
        let paginated = r#"select "foos"."id" from "foos" where "foos"."bar" = $1 order by "foos"."id" asc limit 1 offset 1"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::Postgres, paginated, true),
            LockingKeyStrategy::Direct
        );
        assert_eq!(
            plan_locking_key_strategy(Driver::MySql, paginated, true),
            LockingKeyStrategy::Direct
        );

        let distinct_plain = r#"select distinct "foos"."id" from "foos" where "foos"."bar" = $1"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::Postgres, distinct_plain, true),
            LockingKeyStrategy::RewrittenDirect(
                r#"select "foos"."id" from "foos" where "foos"."bar" = $1 for update"#.to_owned()
            )
        );
        let grouped_mysql =
            r#"select `foos`.`id` from `foos` where `group by` = 'for share' group by `foos`.`id`"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::MySql, grouped_mysql, true),
            LockingKeyStrategy::RewrittenDirect(
                r#"select `foos`.`id` from `foos` where `group by` = 'for share' for update"#.to_owned()
            )
        );

        let param_grouped_pg =
            r#"select "foos"."id" from "foos" where "foos"."bar" = $1 group by coalesce("bar", $2)"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::Postgres, param_grouped_pg, true),
            LockingKeyStrategy::DerivedSubquery
        );
        let param_grouped_mysql =
            r#"select `foos`.`id` from `foos` where `foos`.`bar` = ? group by coalesce(`bar`, ?)"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::MySql, param_grouped_mysql, true),
            LockingKeyStrategy::DerivedSubquery
        );
        // Backslash-escaped quotes in MySQL literals must not hide a following `?` placeholder.
        let param_grouped_mysql_escaped =
            r#"select `foos`.`id` from `foos` group by `id`, concat('it\'s', ?)"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::MySql, param_grouped_mysql_escaped, true),
            LockingKeyStrategy::DerivedSubquery
        );

        let distinct_paginated =
            r#"select distinct "foos"."id" from "foos" order by "foos"."id" asc limit 1 offset 1"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::MySql, distinct_paginated, true),
            LockingKeyStrategy::Direct
        );
        assert_eq!(
            plan_locking_key_strategy(Driver::Postgres, distinct_paginated, true),
            LockingKeyStrategy::DerivedSubquery
        );

        let left_join = r#"select "foos"."id" from "foos" left join "users" on "users"."id" = "foos"."created_by" order by "foos"."id" asc limit 1 offset 1"#;
        assert_eq!(
            plan_locking_key_strategy(Driver::Postgres, left_join, true),
            LockingKeyStrategy::DerivedSubquery
        );
        assert_eq!(
            plan_locking_key_strategy(Driver::MySql, left_join, true),
            LockingKeyStrategy::DerivedSubquery
        );

        let inner_locked_pg = r#"select distinct "audit"."events"."id" as "userstamps_key" from "audit"."events" limit 1 for update"#;
        let stripped = strip_trailing_lock_clause(inner_locked_pg).unwrap();
        assert_eq!(
            stripped,
            r#"select distinct "audit"."events"."id" as "userstamps_key" from "audit"."events" limit 1"#
        );
        let derived_sql =
            build_derived_subquery_lock_sql(Driver::Postgres, "audit.events", "id", stripped).unwrap();
        assert_eq!(
            derived_sql,
            r#"select "id" from "audit"."events" where "id" in (select "userstamps_key" from (select distinct "audit"."events"."id" as "userstamps_key" from "audit"."events" limit 1) as "userstamps_keys") for update"#
        );
        let derived_mysql =
            build_derived_subquery_lock_sql(Driver::MySql, "audit.events", "id", stripped).unwrap();
        assert!(derived_mysql.starts_with("select `id` from `audit`.`events` where `id` in ("));
    }
}
