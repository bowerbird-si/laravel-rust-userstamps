# Getting started

Install `laravel-rust-userstamps`, add the userstamp columns to a table, wire `HasUserstamps` onto a model, and stamp your first writes in Laravel for Rust.

## Prerequisites

- Rust 1.99 or newer (edition 2024).
- A Laravel for Rust 0.3 application (for the adapter crate).

## Install

Add `laravel-rust-userstamps` to your `Cargo.toml`. Because Laravel for Rust 0.3 requires at least one database driver feature, `postgres` is enabled by default:

```toml
[dependencies]
laravel-rust-userstamps = { git = "https://github.com/bowerbird-si/laravel-rust-userstamps" }
```

For SQLite or MySQL, turn off default features and pick your driver feature:

```toml
[dependencies]
laravel-rust-userstamps = { git = "https://github.com/bowerbird-si/laravel-rust-userstamps", default-features = false, features = ["sqlite"] }
```

To use the stamping rules without Laravel for Rust, depend on the framework-free core crate:

```toml
[dependencies]
laravel-rust-userstamps-core = { git = "https://github.com/bowerbird-si/laravel-rust-userstamps" }
```

## Add columns in a migration

Import `UserstampsBlueprintExt` in your migration and call `table.userstamps()` (plus `table.userstamp_soft_deletes()` when your table also uses `table.soft_deletes()`):

```rust
use laravel::db::Transaction;
use laravel_rust_userstamps::UserstampsBlueprintExt as _;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("posts", |table| {
            table.id();
            table.string("title");
            table.timestamps();
            table.soft_deletes();
            table.userstamps();
            table.userstamp_soft_deletes();
        })
        .await
}
```

## Enable userstamps on a model

Mark the model `#[model(hooks)]`, add nullable `created_by`, `updated_by`, and optional `deleted_by` / `deleted_at` fields, and call `impl_userstamps!`:

```rust
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use laravel_rust_userstamps::impl_userstamps;

#[model]
pub struct User {
    pub id: i64,
    pub name: String,
}

#[model(hooks)]
pub struct Post {
    pub id: i64,
    pub title: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
    pub deleted_at: Option<Timestamp>,
    #[belongs_to(foreign_key = "created_by")]
    pub creator: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "updated_by")]
    pub editor: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "deleted_by")]
    pub destroyer: BelongsTo<Option<User>>,
}

impl_userstamps!(Post, user_id = i64, soft_deletes);
```

## Bind the active user and write rows

Attach `UserstampsMiddleware::<User>::new()` to your HTTP routes so authenticated requests populate the active user ID automatically:

```rust
use laravel::Application;
use laravel_rust_userstamps::UserstampsMiddleware;

fn configure_routes() -> laravel::foundation::ApplicationBuilder {
    Application::configure().with_routing(|routes, _| {
        routes.web(|web| {
            web.middleware(UserstampsMiddleware::<User>::new())
                .group(|web| {
                    web.post("/posts", || async { "created" });
                });
        });
    })
}
```

In background jobs, console commands, or tests, wrap writes in `Userstamps::acting_as`:

```rust
use laravel::model::create;
use laravel_rust_userstamps::{Userstamps, UserstampsModelExt as _};

async fn lifecycle_example(author_id: i64, editor_id: i64) -> laravel::Result<()> {
    let mut post = Userstamps::acting_as(author_id, create!(Post { title: "Draft" })).await?;
    assert_eq!(post.created_by, Some(author_id));
    assert_eq!(post.updated_by, Some(author_id));

    Userstamps::acting_as(editor_id, post.update().title("Published")).await?;
    assert_eq!(post.created_by, Some(author_id));
    assert_eq!(post.updated_by, Some(editor_id));

    Userstamps::acting_as(editor_id, post.soft_delete()).await?;
    assert_eq!(post.deleted_by, Some(editor_id));

    Userstamps::acting_as(author_id, post.restore()).await?;
    assert_eq!(post.deleted_by, None);
    assert_eq!(post.updated_by, Some(author_id));

    Ok(())
}
```

A runnable end-to-end version using SQLite lives in [`crates/laravel-rust-userstamps/examples/quickstart.rs`](../crates/laravel-rust-userstamps/examples/quickstart.rs).

## Next

- Configure custom column names, UUID keys, and schema helpers in [Models and migrations](models-and-migrations.md).
- Configure HTTP middleware, custom resolvers, and suppression scopes in [Resolvers and control](resolvers-and-control.md).
- Browse complete end-to-end patterns in the [Cookbook](cookbook.md).
- Compare PHP behaviour and differences in [Migrating from PHP](migrating-from-php.md).
