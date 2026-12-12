//! Rust port of `wildside/userstamps`: framework-free stamping rules for `created_by`,
//! `updated_by`, and `deleted_by` model columns.
//!
//! Upstream: <https://github.com/mattiverse/Laravel-Userstamps> (v4.0.0, MIT License).
//!
//! Community package, not affiliated with Laravel.
//!
//! This crate has zero framework dependencies and models the exact stamping decisions, column name
//! rules, actor resolution precedence, toggle state, and migration column specifications of
//! `wildside/userstamps` 4.0.0. For Laravel for Rust model hooks, relationships, middleware, and
//! schema blueprints, use the `laravel-rust-userstamps` crate.
//!
//! ```
//! use laravel_rust_userstamps_core::{ColumnConfig, StampRecord};
//!
//! let mut record = StampRecord::<i64>::new(ColumnConfig::default(), true);
//! record.apply_create(Some(&1));
//! assert_eq!(record.created_by(), Some(&1));
//! assert_eq!(record.updated_by(), Some(&1));
//!
//! record.apply_update(true, Some(&2));
//! assert_eq!(record.created_by(), Some(&1));
//! assert_eq!(record.updated_by(), Some(&2));
//!
//! record.apply_delete(Some(&3));
//! assert_eq!(record.updated_by(), Some(&2));
//! assert_eq!(record.deleted_by(), Some(&3));
//! assert!(record.is_trashed());
//!
//! record.apply_restore(Some(&4)).expect("soft deletes enabled");
//! assert_eq!(record.deleted_by(), None);
//! assert_eq!(record.updated_by(), Some(&4));
//! assert!(!record.is_trashed());
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod columns;
mod error;
mod migration;
mod rules;

pub use self::columns::{
    ColumnConfig, ColumnConfigBuilder, DEFAULT_CREATED_BY, DEFAULT_DELETED_BY, DEFAULT_UPDATED_BY,
};
pub use self::error::{MAX_COLUMN_NAME_LEN, UserstampsError, validate_column_name};
pub use self::migration::{MigrationColumn, MigrationColumnType, MigrationOp, MigrationSpec};
pub use self::rules::{
    ActorResolver, CreatingPlan, DeletingPlan, RestoringPlan, StampRecord, UpdatingPlan, plan_bulk_delete,
    plan_bulk_update, plan_creating, plan_deleting, plan_restoring, plan_updating,
};
