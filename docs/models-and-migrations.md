# Models and migrations

Configure userstamp columns, soft deletes, UUID identifiers, relationships, and schema Blueprint helpers on Laravel for Rust 0.3 models.

## Model integration

Every userstamped model is declared with `#[model(hooks)]` so Laravel for Rust calls `Hooks::creating`, `Hooks::updating`, and `Hooks::deleting`. You can wire a model in three ways:

1. **`impl_userstamps!`** — generates both `HasUserstamps` and `laravel::model::Hooks`.
2. **Manual `HasUserstamps` + `userstamps_hooks!(MyModel)`** — useful when you want explicit trait control without writing hook boilerplate.
3. **Manual `HasUserstamps` + manual `Hooks`** — call `laravel_rust_userstamps::creating(draft).await?`, `updating(self, changes).await?`, and `deleting(self).await?` alongside your own model hook logic.

### Standard model (no soft deletes)

```rust
use laravel::model::model;
use laravel_rust_userstamps::impl_userstamps;

#[model(hooks)]
pub struct Note {
    pub id: i64,
    pub body: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
}

impl_userstamps!(Note, user_id = i64);
```

### Custom column names and disabled columns

Pass field identifiers to `impl_userstamps!`, or `none` to disable any individual column (matching `const CREATED_BY = null` / `UPDATED_BY = null` / `DELETED_BY = null` in PHP):

```rust
use laravel::model::model;
use laravel::time::Timestamp;
use laravel_rust_userstamps::impl_userstamps;

#[model(hooks)]
pub struct Article {
    pub id: i64,
    pub title: String,
    pub alt_created_by: Option<i64>,
    pub alt_updated_by: Option<i64>,
    pub alt_deleted_by: Option<i64>,
    pub deleted_at: Option<Timestamp>,
}

impl_userstamps!(
    Article,
    user_id = i64,
    created_by = alt_created_by,
    updated_by = alt_updated_by,
    deleted_by = alt_deleted_by,
    deleted_at = deleted_at,
);
```

To disable `deleted_by` while keeping `created_by` and `updated_by`:

```rust
impl_userstamps!(
    Article,
    user_id = i64,
    created_by = alt_created_by,
    updated_by = alt_updated_by,
    deleted_by = none,
    deleted_at = deleted_at,
);
```

Note that matching `wildside/userstamps` 4.0.0, disabling `created_by` (`created_by = none`) also skips setting `updated_by` during `create` (updates still stamp `updated_by` normally).

All configured column names are validated against `[A-Za-z_][A-Za-z0-9_]*` (1 to 64 ASCII bytes). Invalid names return `UserstampsError::InvalidColumnName`.

## UUID and string user IDs

Any type implementing `StampId` (`i16`, `i32`, `i64`, `u16`, `u32`, `u64`, `String`, `uuid::Uuid`, `ulid::Ulid`, and compatible newtypes) works as `user_id`:

```rust
use laravel::model::model;
use laravel::time::Timestamp;
use laravel_rust_userstamps::impl_userstamps;
use uuid::Uuid;

#[model(hooks)]
pub struct Document {
    pub id: i64,
    pub title: String,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub deleted_by: Option<Uuid>,
    pub deleted_at: Option<Timestamp>,
}

impl_userstamps!(Document, user_id = Uuid, soft_deletes);
```

## Soft deletes, restore, and force delete

Laravel for Rust 0.3 does not yet include built-in soft deletes on `#[model]`. `UserstampsModelExt` provides the full lifecycle directly:

- `model.soft_delete().await?` — guards the SQL `UPDATE` with `deleted_at IS NULL`, stamps `deleted_by` (preserving any pre-populated non-`None` `deleted_by`), sets `deleted_at` to the current timestamp, and writes without running `Hooks::updating` so `updated_by` stays unchanged. Returns `Ok(true)` when a live row transitioned, or `Ok(false)` if another caller already deleted it (leaving `self` untouched in memory).
- `model.restore().await?` — guards the SQL `UPDATE` with `deleted_at IS NOT NULL`, clears `deleted_at` and (when userstamping is enabled) clears `deleted_by` to `NULL` and updates `updated_by` to the current user if one is resolved. Returns `Ok(true)` when a trashed row was restored, or `Ok(false)` on a live/missing row (preserving `updated_by`).
- `model.force_delete().await?` — when soft deletes are enabled and the persisted `deleted_by` is unset, writes the active actor inside the same database transaction immediately before the SQL `DELETE` so delete triggers see the deleting actor, then deletes the row and returns `Ok(true)` (retaining in-memory `deleted_at`, matching Eloquent) or `Ok(false)` if no row matched.
- `model.force_delete_with_actor(actor).await?` — supplies an explicit actor for a missing stamp. Laravel models expose the current field value without its history, so a `deleted_by` value on an in-memory copy cannot indicate an override.
- `model.is_trashed()` — returns `true` when `deleted_at` is set.

Calling `soft_delete()` or `restore()` on a model where `USES_SOFT_DELETES` is `false` returns an error wrapping `UserstampsError::SoftDeletesDisabled`.

For queries, `UserstampsQueryExt` adds `without_trashed()` and `only_trashed()` filters alongside `update_with_userstamps(values)` and `delete_with_userstamps()`. Both bulk methods apply directly to the query as filtered: chain `.without_trashed()` to exclude already-trashed rows, `.only_trashed()` to target trashed rows, or leave unfiltered for `withTrashed()` behaviour. On hard-deleting models that declare a `deleted_by` column, `delete_with_userstamps()` captures the matching primary keys, then stamps and deletes by those keys inside one transaction. On SQLite, the returned count excludes rows skipped by a delete trigger. A trigger that skips a row can still leave its pre-delete stamp.

Keep `created_by`, `updated_by`, and `deleted_by` out of untrusted `#[derive(Fill)]` request input structs, because explicit creation and deletion stamps are preserved to match PHP parity (see [Security](security.md)).

## Relationships

Declare native `#[belongs_to]` relations on your model for eager loading with `.with(...)`:

```rust
use laravel::model::{BelongsTo, model};

#[model(hooks)]
pub struct Ticket {
    pub id: i64,
    pub title: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
    #[belongs_to(foreign_key = "created_by")]
    pub creator: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "updated_by")]
    pub editor: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "deleted_by")]
    pub destroyer: BelongsTo<Option<User>>,
}
```

When a model does not declare `#[belongs_to]` fields, `UserstampsModelExt` also provides `find_creator::<User>()`, `find_editor::<User>()`, `find_destroyer::<User>()`, and query builders `creator_query::<User>()`, `editor_query::<User>()`, and `destroyer_query::<User>()`.

## Schema Blueprint helpers

`UserstampsBlueprintExt` mirrors all eight Blueprint macros from PHP's `UserstampsServiceProvider`, plus validated custom-column variants:

| Method | PHP macro | Effect |
| --- | --- | --- |
| `table.userstamps()` | `$table->userstamps()` | Adds nullable `foreign_id("created_by")` and `foreign_id("updated_by")` |
| `table.userstamp_soft_deletes()` | `$table->userstampSoftDeletes()` | Adds nullable `foreign_id("deleted_by")` |
| `table.drop_userstamps()` | `$table->dropUserstamps()` | Drops `created_by` and `updated_by` |
| `table.drop_userstamp_soft_deletes()` | `$table->dropUserstampSoftDeletes()` | Drops `deleted_by` |
| `table.userstamps_uuid()` | `$table->userstampsUuid()` | Adds nullable `foreign_uuid("created_by")` and `foreign_uuid("updated_by")` |
| `table.userstamps_uuid_soft_deletes()` | `$table->userstampsUuidSoftDeletes()` | Adds nullable `foreign_uuid("deleted_by")` |
| `table.drop_userstamps_uuid()` | `$table->dropUserstampsUuid()` | Drops `created_by` and `updated_by` |
| `table.drop_userstamps_uuid_soft_deletes()` | `$table->dropUserstampsUuidSoftDeletes()` | Drops `deleted_by` |
| `table.userstamps_with(c, u)` | — | Validated custom unsigned big integer `created_by` and `updated_by` |
| `table.userstamp_soft_deletes_with(d)` | — | Validated custom unsigned big integer `deleted_by` |
| `table.userstamps_uuid_with(c, u)` | — | Validated custom UUID `created_by` and `updated_by` |
| `table.userstamps_uuid_soft_deletes_with(d)` | — | Validated custom UUID `deleted_by` |
