//! Rust port of `wildside/userstamps`: automatically maintain `created_by`, `updated_by`, and
//! `deleted_by` columns on Laravel for Rust 0.3 models.
//!
//! Upstream: <https://github.com/mattiverse/Laravel-Userstamps> (v4.0.0, MIT License).
//!
//! Community package, not affiliated with Laravel.
//!
//! # Quick overview
//!
//! 1. Add userstamp columns in your migration using [`UserstampsBlueprintExt`]
//!    (`table.userstamps()`, `table.userstamp_soft_deletes()`, or the UUID variants).
//! 2. Declare your model with `#[laravel::model::model(hooks)]` and implement [`HasUserstamps`]
//!    plus [`laravel::model::Hooks`] (or call [`impl_userstamps!`]).
//! 3. Bind the active user ID via [`UserstampsMiddleware`] on HTTP routes, [`Userstamps::with_auth`]
//!    for live [`laravel::auth::Auth`] handles, [`Userstamps::acting_as`] in jobs/commands/tests, or
//!    [`UserstampsServiceProvider::resolve_using`] for a custom resolution strategy.
//!
//! ```no_run
//! use laravel::model::{BelongsTo, create, model};
//! use laravel::time::Timestamp;
//! use laravel_rust_userstamps::{Userstamps, UserstampsModelExt as _, impl_userstamps};
//!
//! #[model]
//! pub struct User {
//!     pub id: i64,
//!     pub name: String,
//! }
//!
//! #[model(hooks)]
//! pub struct Post {
//!     pub id: i64,
//!     pub title: String,
//!     pub created_by: Option<i64>,
//!     pub updated_by: Option<i64>,
//!     pub deleted_by: Option<i64>,
//!     pub deleted_at: Option<Timestamp>,
//!     #[belongs_to(foreign_key = "created_by")]
//!     pub creator: BelongsTo<Option<User>>,
//! }
//!
//! impl_userstamps!(Post, user_id = i64, soft_deletes);
//!
//! # async fn example() -> laravel::Result<()> {
//! let mut post = Userstamps::acting_as(1_i64, create!(Post { title: "Hello" })).await?;
//! assert_eq!(post.created_by, Some(1));
//! assert_eq!(post.updated_by, Some(1));
//!
//! Userstamps::acting_as(2_i64, post.soft_delete()).await?;
//! assert_eq!(post.deleted_by, Some(2));
//! assert_eq!(post.updated_by, Some(1));
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod middleware;
mod migration;
mod model;
mod provider;
mod scope;

pub use laravel_rust_userstamps_core::{
    ActorResolver, ColumnConfig, ColumnConfigBuilder, CreatingPlan, DEFAULT_CREATED_BY, DEFAULT_DELETED_BY,
    DEFAULT_UPDATED_BY, DeletingPlan, MAX_COLUMN_NAME_LEN, MigrationColumn, MigrationColumnType, MigrationOp,
    MigrationSpec, RestoringPlan, StampRecord, UpdatingPlan, UserstampsError, plan_bulk_delete,
    plan_bulk_update, plan_creating, plan_deleting, plan_restoring, plan_updating, validate_column_name,
};

pub use self::middleware::{AuthenticateAndStampVia, UserstampsMiddleware, UserstampsMiddlewareVia};
pub use self::migration::UserstampsBlueprintExt;
pub use self::model::{
    HasUserstamps, StampId, UserstampsModelExt, UserstampsQueryExt, creating, deleting, updating,
};
pub use self::provider::UserstampsServiceProvider;
pub use self::scope::Userstamps;
