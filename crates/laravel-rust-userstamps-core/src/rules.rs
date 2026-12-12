//! Pure stamping rules matching `wildside/userstamps` 4.0.0 listeners and scope macros.
//!
//! Provenance: behaviour ported from `wildside/userstamps` 4.0.0
//! (commit `c8481e12b07d5fefa833521153ba9517521de016`, MIT License).

use crate::{ColumnConfig, UserstampsError};

/// Column assignments decided for a model creation event (`Creating::handle` in PHP).
///
/// `Some((col, Some(id)))` writes the resolved user ID; `Some((col, None))` writes an explicit SQL
/// `NULL` (overriding any non-null database column default on guest creation, matching PHP); `None`
/// leaves the column untouched (when userstamping is stopped, the column is disabled, or the
/// caller already provided an explicit value).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CreatingPlan<'a, Id> {
    /// Column name and optional user ID to write for `created_by`, if any.
    pub set_created_by: Option<(&'a str, Option<Id>)>,
    /// Column name and optional user ID to write for `updated_by`, if any.
    pub set_updated_by: Option<(&'a str, Option<Id>)>,
}

impl<Id> Default for CreatingPlan<'_, Id> {
    fn default() -> Self {
        Self {
            set_created_by: None,
            set_updated_by: None,
        }
    }
}

impl<Id> CreatingPlan<'_, Id> {
    /// Returns `true` when neither `created_by` nor `updated_by` will be written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.set_created_by.is_none() && self.set_updated_by.is_none()
    }
}

/// Column assignment decided for a model update event (`Updating::handle` in PHP).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct UpdatingPlan<'a, Id> {
    /// Column name and user ID to write for `updated_by`, if any.
    pub set_updated_by: Option<(&'a str, Id)>,
}

impl<Id> Default for UpdatingPlan<'_, Id> {
    fn default() -> Self {
        Self { set_updated_by: None }
    }
}

impl<Id> UpdatingPlan<'_, Id> {
    /// Returns `true` when `updated_by` will not be written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.set_updated_by.is_none()
    }
}

/// Column assignment decided for a model delete event (`Deleting::handle` in PHP).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeletingPlan<'a, Id> {
    /// Column name and user ID to write for `deleted_by`, if any.
    pub set_deleted_by: Option<(&'a str, Id)>,
}

impl<Id> Default for DeletingPlan<'_, Id> {
    fn default() -> Self {
        Self { set_deleted_by: None }
    }
}

impl<Id> DeletingPlan<'_, Id> {
    /// Returns `true` when `deleted_by` will not be written.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.set_deleted_by.is_none()
    }
}

/// Column changes decided for restoring a soft-deleted model (`Restoring::handle` plus the
/// subsequent `Updating::handle` triggered by Eloquent's `restore()` save in PHP).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RestoringPlan<'a, Id> {
    /// Column name to clear to `NULL` for `deleted_by`, if any.
    pub clear_deleted_by: Option<&'a str>,
    /// Column name and user ID to write for `updated_by` when saving the restored row, if any.
    pub set_updated_by: Option<(&'a str, Id)>,
}

impl<Id> Default for RestoringPlan<'_, Id> {
    fn default() -> Self {
        Self {
            clear_deleted_by: None,
            set_updated_by: None,
        }
    }
}

impl<Id> RestoringPlan<'_, Id> {
    /// Returns `true` when neither `deleted_by` nor `updated_by` will change.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.clear_deleted_by.is_none() && self.set_updated_by.is_none()
    }
}

/// Computes the stamp writes for creating a new row (`Mattiverse\Userstamps\Listeners\Creating::handle`
/// in PHP).
///
/// Mirrors PHP's exact conditions:
/// - If `userstamping` is `false` or `columns.created_by()` is `None`, returns an empty plan
///   (neither `created_by` nor `updated_by` is set on create).
/// - If `current_created_by` is `None`, schedules `(created_col, resolved_user.cloned())` — writing
///   an explicit `None` (`NULL`) on guest creation so database defaults cannot supply an actor.
/// - If `columns.updated_by()` is `Some` and `current_updated_by` is `None`, schedules
///   `(updated_col, resolved_user.cloned())`.
/// - Pre-populated non-`None` values are preserved.
///
/// ```
/// use laravel_rust_userstamps_core::{ColumnConfig, plan_creating};
///
/// let cols = ColumnConfig::default();
/// let plan = plan_creating(&cols, true, None, None, Some(&1_i64));
/// assert_eq!(plan.set_created_by, Some(("created_by", Some(1))));
/// assert_eq!(plan.set_updated_by, Some(("updated_by", Some(1))));
///
/// // Guest creation writes explicit NULLs to override any database column defaults.
/// let guest = plan_creating(&cols, true, None, None, None::<&i64>);
/// assert_eq!(guest.set_created_by, Some(("created_by", None)));
/// assert_eq!(guest.set_updated_by, Some(("updated_by", None)));
///
/// // Pre-populated created_by is preserved while updated_by is filled.
/// let plan = plan_creating(&cols, true, Some(&2_i64), None, Some(&1_i64));
/// assert_eq!(plan.set_created_by, None);
/// assert_eq!(plan.set_updated_by, Some(("updated_by", Some(1))));
/// ```
#[must_use]
pub fn plan_creating<'a, Id: Clone>(
    columns: &'a ColumnConfig,
    userstamping: bool,
    current_created_by: Option<&Id>,
    current_updated_by: Option<&Id>,
    resolved_user: Option<&Id>,
) -> CreatingPlan<'a, Id> {
    let Some(created_col) = columns.created_by() else {
        return CreatingPlan::default();
    };
    if !userstamping {
        return CreatingPlan::default();
    }

    let set_created_by = if current_created_by.is_none() {
        Some((created_col, resolved_user.cloned()))
    } else {
        None
    };

    let set_updated_by = match columns.updated_by() {
        Some(updated_col) if current_updated_by.is_none() => Some((updated_col, resolved_user.cloned())),
        _ => None,
    };

    CreatingPlan {
        set_created_by,
        set_updated_by,
    }
}

/// Computes the stamp write for updating an existing row
/// (`Mattiverse\Userstamps\Listeners\Updating::handle` in PHP).
///
/// Returns an empty plan when `userstamping` is `false`, `columns.updated_by()` is `None`, or
/// `resolved_user` is `None` (preserving the previous `updated_by` for unauthenticated updates).
///
/// ```
/// use laravel_rust_userstamps_core::{ColumnConfig, plan_updating};
///
/// let cols = ColumnConfig::default();
/// assert_eq!(
///     plan_updating(&cols, true, Some(&2_i64)).set_updated_by,
///     Some(("updated_by", 2))
/// );
/// assert_eq!(plan_updating(&cols, true, None::<&i64>).set_updated_by, None);
/// ```
#[must_use]
pub fn plan_updating<'a, Id: Clone>(
    columns: &'a ColumnConfig,
    userstamping: bool,
    resolved_user: Option<&Id>,
) -> UpdatingPlan<'a, Id> {
    if !userstamping {
        return UpdatingPlan::default();
    }
    let (Some(updated_col), Some(user)) = (columns.updated_by(), resolved_user) else {
        return UpdatingPlan::default();
    };
    UpdatingPlan {
        set_updated_by: Some((updated_col, user.clone())),
    }
}

/// Computes the stamp write for deleting a row (`Mattiverse\Userstamps\Listeners\Deleting::handle`
/// in PHP).
///
/// Only active when `uses_soft_deletes` is `true` (matching `registerListeners()` in PHP).
/// Preserves an already non-`None` `current_deleted_by` value and never modifies `updated_by`.
///
/// ```
/// use laravel_rust_userstamps_core::{ColumnConfig, plan_deleting};
///
/// let cols = ColumnConfig::default();
/// assert_eq!(
///     plan_deleting(&cols, true, true, None, Some(&2_i64)).set_deleted_by,
///     Some(("deleted_by", 2))
/// );
/// // Non-soft-delete models never populate deleted_by.
/// assert_eq!(
///     plan_deleting(&cols, true, false, None, Some(&2_i64)).set_deleted_by,
///     None
/// );
/// ```
#[must_use]
pub fn plan_deleting<'a, Id: Clone>(
    columns: &'a ColumnConfig,
    userstamping: bool,
    uses_soft_deletes: bool,
    current_deleted_by: Option<&Id>,
    resolved_user: Option<&Id>,
) -> DeletingPlan<'a, Id> {
    if !uses_soft_deletes || !userstamping {
        return DeletingPlan::default();
    }
    let Some(deleted_col) = columns.deleted_by() else {
        return DeletingPlan::default();
    };
    if current_deleted_by.is_some() {
        return DeletingPlan::default();
    }
    DeletingPlan {
        set_deleted_by: resolved_user.cloned().map(|id| (deleted_col, id)),
    }
}

/// Computes the stamp changes for restoring a soft-deleted row
/// (`Mattiverse\Userstamps\Listeners\Restoring::handle` plus the `Updating::handle` pass that
/// Eloquent's `restore()` runs when saving `deleted_at = null`).
///
/// ```
/// use laravel_rust_userstamps_core::{ColumnConfig, plan_restoring};
///
/// let cols = ColumnConfig::default();
/// let plan = plan_restoring(&cols, true, true, Some(&3_i64));
/// assert_eq!(plan.clear_deleted_by, Some("deleted_by"));
/// assert_eq!(plan.set_updated_by, Some(("updated_by", 3)));
///
/// // Guest restore still clears deleted_by while leaving updated_by untouched.
/// let guest = plan_restoring(&cols, true, true, None::<&i64>);
/// assert_eq!(guest.clear_deleted_by, Some("deleted_by"));
/// assert_eq!(guest.set_updated_by, None);
/// ```
#[must_use]
pub fn plan_restoring<'a, Id: Clone>(
    columns: &'a ColumnConfig,
    userstamping: bool,
    uses_soft_deletes: bool,
    resolved_user: Option<&Id>,
) -> RestoringPlan<'a, Id> {
    if !uses_soft_deletes || !userstamping {
        return RestoringPlan::default();
    }
    let clear_deleted_by = columns.deleted_by();
    let set_updated_by = plan_updating(columns, userstamping, resolved_user).set_updated_by;
    RestoringPlan {
        clear_deleted_by,
        set_updated_by,
    }
}

/// Computes the extra column assignment for a bulk `updateWithUserstamps` query
/// (`UserstampsScope::extend` in PHP).
///
/// Returns `None` when userstamping is stopped, `resolved_user` is `None`, or `updated_by` is
/// disabled.
#[must_use]
pub fn plan_bulk_update<'a, Id: Clone>(
    columns: &'a ColumnConfig,
    userstamping: bool,
    resolved_user: Option<&Id>,
) -> Option<(&'a str, Id)> {
    plan_updating(columns, userstamping, resolved_user).set_updated_by
}

/// Computes the `deleted_by` assignment for a bulk `deleteWithUserstamps` query
/// (`UserstampsScope::extend` in PHP).
///
/// Returns `None` when userstamping is stopped, `resolved_user` is `None`, or `deleted_by` is
/// disabled. Never modifies `updated_by`.
#[must_use]
pub fn plan_bulk_delete<'a, Id: Clone>(
    columns: &'a ColumnConfig,
    userstamping: bool,
    resolved_user: Option<&Id>,
) -> Option<(&'a str, Id)> {
    if !userstamping {
        return None;
    }
    let (Some(deleted_col), Some(user)) = (columns.deleted_by(), resolved_user) else {
        return None;
    };
    Some((deleted_col, user.clone()))
}

/// Framework-free strategy that resolves the active actor ID for userstamping
/// (`Mattiverse\Userstamps\Userstamps::getUserId()` and `resolveUsing()` in PHP).
///
/// By default returns the authenticated user ID (`ActorResolver::DefaultAuth`). When overridden
/// with [`ActorResolver::custom`], the custom value (including `None`) overrides the authenticated
/// user, matching PHP's `Userstamps::resolveUsing()`.
///
/// ```
/// use laravel_rust_userstamps_core::ActorResolver;
///
/// let default_resolver = ActorResolver::<i64>::default();
/// assert_eq!(default_resolver.resolve(Some(&1)), Some(1));
///
/// let custom = ActorResolver::custom(Some(42_i64));
/// assert_eq!(custom.resolve(Some(&1)), Some(42));
///
/// let custom_null = ActorResolver::<i64>::custom(None);
/// assert_eq!(custom_null.resolve(Some(&1)), None);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ActorResolver<Id> {
    /// Use the authenticated user ID supplied by the host framework (`Auth::id()` in PHP).
    #[default]
    DefaultAuth,
    /// Use a custom resolved user ID (or `None`), overriding the authenticated user
    /// (`Userstamps::resolveUsing()` in PHP).
    Custom(Option<Id>),
}

impl<Id: Clone> ActorResolver<Id> {
    /// Creates a custom override that always resolves to `value`, ignoring the authenticated user.
    #[must_use]
    pub const fn custom(value: Option<Id>) -> Self {
        Self::Custom(value)
    }

    /// Resolves the effective user ID given the currently authenticated user ID.
    #[must_use]
    pub fn resolve(&self, auth_user: Option<&Id>) -> Option<Id> {
        match self {
            Self::DefaultAuth => auth_user.cloned(),
            Self::Custom(value) => value.clone(),
        }
    }
}

/// Stateful, framework-free record tracking a single model's userstamps columns and toggle flag.
///
/// Mirrors the per-model state maintained by PHP's `Mattiverse\Userstamps\Traits\Userstamps` trait
/// (`$userstamping`, `usingSoftDeletes()`, `stopUserstamping()`, `startUserstamping()`,
/// `isUserstamping()`, and column values across create, update, soft delete, restore, and force
/// delete).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampRecord<Id> {
    columns: ColumnConfig,
    uses_soft_deletes: bool,
    userstamping: bool,
    exists: bool,
    trashed: bool,
    created_by: Option<Id>,
    updated_by: Option<Id>,
    deleted_by: Option<Id>,
}

impl<Id: Clone> StampRecord<Id> {
    /// Creates a new unsaved record with `userstamping = true`.
    #[must_use]
    pub const fn new(columns: ColumnConfig, uses_soft_deletes: bool) -> Self {
        Self {
            columns,
            uses_soft_deletes,
            userstamping: true,
            exists: false,
            trashed: false,
            created_by: None,
            updated_by: None,
            deleted_by: None,
        }
    }

    /// Returns the column configuration.
    #[must_use]
    pub const fn columns(&self) -> &ColumnConfig {
        &self.columns
    }

    /// Returns whether this model uses soft deletes (`Userstamps::usingSoftDeletes()` in PHP).
    #[must_use]
    pub const fn using_soft_deletes(&self) -> bool {
        self.uses_soft_deletes
    }

    /// Returns whether automatic userstamping is currently enabled
    /// (`Userstamps::isUserstamping()` in PHP).
    #[must_use]
    pub const fn is_userstamping(&self) -> bool {
        self.userstamping
    }

    /// Disables automatic userstamping on this record (`Userstamps::stopUserstamping()` in PHP).
    pub const fn stop_userstamping(&mut self) {
        self.userstamping = false;
    }

    /// Re-enables automatic userstamping on this record (`Userstamps::startUserstamping()` in PHP).
    pub const fn start_userstamping(&mut self) {
        self.userstamping = true;
    }

    /// Returns whether the record currently exists in storage (becomes `false` after hard delete
    /// or force delete).
    #[must_use]
    pub const fn exists(&self) -> bool {
        self.exists
    }

    /// Returns whether the record is currently soft-deleted.
    #[must_use]
    pub const fn is_trashed(&self) -> bool {
        self.trashed
    }

    /// Returns the current `created_by` value.
    #[must_use]
    pub const fn created_by(&self) -> Option<&Id> {
        self.created_by.as_ref()
    }

    /// Returns the current `updated_by` value.
    #[must_use]
    pub const fn updated_by(&self) -> Option<&Id> {
        self.updated_by.as_ref()
    }

    /// Returns the current `deleted_by` value.
    #[must_use]
    pub const fn deleted_by(&self) -> Option<&Id> {
        self.deleted_by.as_ref()
    }

    /// Pre-populates `created_by` (for testing or explicit caller-provided values before create).
    pub fn set_created_by(&mut self, value: Option<Id>) {
        self.created_by = value;
    }

    /// Pre-populates `updated_by` (for testing or explicit caller-provided values before create).
    pub fn set_updated_by(&mut self, value: Option<Id>) {
        self.updated_by = value;
    }

    /// Pre-populates `deleted_by` (for explicit caller-provided values before delete).
    pub fn set_deleted_by(&mut self, value: Option<Id>) {
        self.deleted_by = value;
    }

    /// Applies the create lifecycle rules (`Creating::handle` in PHP).
    pub fn apply_create(&mut self, resolved_user: Option<&Id>) {
        let plan = plan_creating(
            &self.columns,
            self.userstamping,
            self.created_by.as_ref(),
            self.updated_by.as_ref(),
            resolved_user,
        );
        if let Some((_, val)) = plan.set_created_by {
            self.created_by = val;
        }
        if let Some((_, val)) = plan.set_updated_by {
            self.updated_by = val;
        }
        self.exists = true;
        self.trashed = false;
    }

    /// Applies the update lifecycle rules (`Updating::handle` in PHP).
    ///
    /// When `has_changes` is `false` (no dirty attributes), no update runs and `updated_by` is
    /// unchanged.
    pub fn apply_update(&mut self, has_changes: bool, resolved_user: Option<&Id>) {
        if !has_changes {
            return;
        }
        let plan = plan_updating(&self.columns, self.userstamping, resolved_user);
        if let Some((_, id)) = plan.set_updated_by {
            self.updated_by = Some(id);
        }
    }

    /// Applies the delete lifecycle rules (`Deleting::handle` in PHP).
    ///
    /// For soft-deleting models, stamps `deleted_by` without changing `updated_by` and marks the
    /// record trashed. For non-soft-deleting models, marks the record deleted (`exists = false`)
    /// without touching `deleted_by`.
    pub fn apply_delete(&mut self, resolved_user: Option<&Id>) {
        if self.uses_soft_deletes {
            let plan = plan_deleting(
                &self.columns,
                self.userstamping,
                true,
                self.deleted_by.as_ref(),
                resolved_user,
            );
            if let Some((_, id)) = plan.set_deleted_by {
                self.deleted_by = Some(id);
            }
            self.trashed = true;
        } else {
            self.exists = false;
            self.trashed = false;
        }
    }

    /// Applies the restore lifecycle rules (`Restoring::handle` plus `Updating::handle` on save in
    /// PHP).
    ///
    /// Restoring a clean, untrashed record is a no-op and preserves `updated_by`.
    ///
    /// # Errors
    ///
    /// Returns [`UserstampsError::SoftDeletesDisabled`] when called on a record without soft
    /// deletes enabled.
    pub fn apply_restore(&mut self, resolved_user: Option<&Id>) -> Result<(), UserstampsError> {
        if !self.uses_soft_deletes {
            return Err(UserstampsError::SoftDeletesDisabled);
        }
        if !self.trashed {
            return Ok(());
        }
        let plan = plan_restoring(&self.columns, self.userstamping, true, resolved_user);
        if plan.clear_deleted_by.is_some() {
            self.deleted_by = None;
        }
        if let Some((_, id)) = plan.set_updated_by {
            self.updated_by = Some(id);
        }
        self.trashed = false;
        Ok(())
    }

    /// Applies force-delete lifecycle rules (`Model::forceDelete()` with `Deleting::handle` in
    /// PHP).
    ///
    /// Runs `Deleting::handle` on the in-memory `deleted_by` column when soft deletes are enabled
    /// (preserving any existing `deleted_by`), removes the record (`exists = false`), and retains
    /// the in-memory `trashed` state matching Eloquent.
    pub fn apply_force_delete(&mut self, resolved_user: Option<&Id>) {
        if self.uses_soft_deletes {
            let plan = plan_deleting(
                &self.columns,
                self.userstamping,
                true,
                self.deleted_by.as_ref(),
                resolved_user,
            );
            if let Some((_, id)) = plan.set_deleted_by {
                self.deleted_by = Some(id);
            }
        }
        self.exists = false;
    }
}
