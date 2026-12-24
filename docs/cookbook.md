# Cookbook

End-to-end recipes for common userstamping workflows in Laravel for Rust 0.5 applications.

## Stamp models in authenticated HTTP handlers

**Goal:** Automatically populate `created_by` and `updated_by` on writes inside authenticated web routes, including handlers that log a user in or out mid-request.

**Setup:** Enable the `database` driver feature matching your database, register your session guard with `with_auth`, and attach `UserstampsMiddleware::<User>::new()` to your route group.

```rust
use laravel::Application;
use laravel::auth::{Auth, Authenticatable, UserProvider};
use laravel::http::Json;
use laravel::model::{create, model};
use laravel_rust_userstamps::{Userstamps, UserstampsMiddleware, impl_userstamps};

#[model(table = "users")]
pub struct User {
    pub id: i64,
    pub name: String,
}

#[model(table = "posts", hooks)]
pub struct Post {
    pub id: i64,
    pub title: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
}

impl_userstamps!(Post, user_id = i64);

async fn create_post() -> laravel::Result<Json<Post>> {
    let post = create!(Post { title: "New article" }).await?;
    Ok(Json(post))
}

async fn login_and_publish(auth: Auth<User>) -> laravel::Result<Json<Post>> {
    let user = User::find_or_fail(1_i64).await?;
    auth.login(&user).await?;

    let post = Userstamps::with_auth(auth, create!(Post { title: "Published" })).await?;
    Ok(Json(post))
}

fn build_app<P: UserProvider<User = User>>() -> laravel::foundation::ApplicationBuilder {
    Application::configure()
        .with_auth(|auth, _| {
            auth.session::<P>();
        })
        .with_routing(|routes, _| {
            routes.web(|web| {
                web.middleware(UserstampsMiddleware::<User>::new())
                    .group(|web| {
                        web.post("/posts", create_post);
                        web.post("/login-publish", login_and_publish);
                    });
            });
        })
}
```

**How it works and pitfalls:** `UserstampsMiddleware` snapshots the authenticated user once before `next.run(request)`. On normal authenticated routes, `create_post` needs no `Auth` argument at all. If a handler changes auth state mid-request (`auth.login` or `auth.logout`), wrap the writes in `Userstamps::with_auth` so `auth.id().await` is read live.

## Soft-delete, inspect destroyer, restore, and force-delete

**Goal:** Record who deleted a row without overwriting `updated_by`, load the `creator`, `editor`, and `destroyer` users, clear `deleted_by` on restore, and permanently remove rows with `force_delete`.

**Setup:** Include `table.soft_deletes()`, `table.userstamps()`, and `table.userstamp_soft_deletes()` in your migration, and use `impl_userstamps!(Post, user_id = i64, soft_deletes)`.

```rust
use laravel::model::{BelongsTo, create, model};
use laravel::time::Timestamp;
use laravel_rust_userstamps::{
    Userstamps, UserstampsModelExt as _, UserstampsQueryExt as _, impl_userstamps,
};

#[model(table = "users")]
pub struct User {
    pub id: i64,
    pub name: String,
}

#[model(table = "posts", hooks)]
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

async fn soft_delete_and_restore(
    author_id: i64,
    moderator_id: i64,
    admin_id: i64,
) -> laravel::Result<()> {
    let mut post = Userstamps::acting_as(author_id, create!(Post { title: "Spec" })).await?;

    // Soft delete sets deleted_by = moderator_id without changing updated_by.
    Userstamps::acting_as(moderator_id, post.soft_delete()).await?;
    assert_eq!(post.updated_by, Some(author_id));
    assert_eq!(post.deleted_by, Some(moderator_id));

    // Query trashed rows and eager-load all three user relations.
    let trashed = Post::query()
        .only_trashed()
        .with((Post::creator, Post::editor, Post::destroyer))
        .find_or_fail(post.id)
        .await?;
    assert_eq!(trashed.destroyer.as_ref().map(|u| u.id), Some(moderator_id));

    // Restore clears deleted_by and updates updated_by to admin_id.
    Userstamps::acting_as(admin_id, post.restore()).await?;
    assert_eq!(post.deleted_by, None);
    assert_eq!(post.updated_by, Some(admin_id));

    // Permanently remove the row.
    Userstamps::acting_as(admin_id, post.force_delete()).await?;
    assert!(Post::find(post.id).await?.is_none());
    Ok(())
}
```

**How it works and pitfalls:** Built-in `post.delete()` in Laravel for Rust 0.5 performs a hard SQL `DELETE`. Always call `post.soft_delete()` when you want soft-delete stamping, and chain `.without_trashed()` on `Post::query()` to exclude soft-deleted rows.

## Bulk update and bulk soft-delete with userstamps

**Goal:** Update or soft-delete many rows in a single SQL statement while keeping `updated_by` and `deleted_by` accurate.

**Setup:** Import `UserstampsQueryExt` and `laravel::db::values`.

```rust
use laravel::db::values;
use laravel_rust_userstamps::{Userstamps, UserstampsQueryExt as _};

async fn bulk_archive(actor_id: i64) -> laravel::Result<(u64, u64)> {
    let updated = Userstamps::acting_as(
        actor_id,
        Post::query()
            .without_trashed()
            .filter(Post::title.starts_with("Draft:"))
            .update_with_userstamps(values! { title: "Archived" }),
    )
    .await?;

    let deleted = Userstamps::acting_as(
        actor_id,
        Post::query()
            .filter(Post::title.eq("Archived"))
            .delete_with_userstamps(),
    )
    .await?;

    Ok((updated, deleted))
}
```

**How it works and pitfalls:** Standard `Post::query().update()` bypasses model hooks. `update_with_userstamps` injects `updated_by` when an actor is resolved and userstamping is enabled; `delete_with_userstamps` sets `deleted_at` and `deleted_by` on non-trashed rows without changing `updated_by`. When no actor is resolved (guest), both methods still execute the query without overwriting the stamp columns.

## Use UUID user IDs and an application-wide custom resolver

**Goal:** Stamp models with UUID actors resolved from an application-level strategy registered in `UserstampsServiceProvider`.

**Setup:** Create UUID columns with `table.userstamps_uuid()` and `table.userstamps_uuid_soft_deletes()`, and declare `Option<Uuid>` fields on the model.

```rust
use laravel::Application;
use laravel::model::{create, model};
use laravel::time::Timestamp;
use laravel_rust_userstamps::{
    UserstampsBlueprintExt as _, UserstampsServiceProvider, impl_userstamps,
};
use uuid::Uuid;

#[model(table = "audit_docs", hooks)]
pub struct AuditDoc {
    pub id: i64,
    pub title: String,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub deleted_by: Option<Uuid>,
    pub deleted_at: Option<Timestamp>,
}

impl_userstamps!(AuditDoc, user_id = Uuid, soft_deletes);

fn app_with_uuid_resolver(service_actor: Uuid) -> laravel::foundation::ApplicationBuilder {
    Application::configure().with_providers(move |providers| {
        providers.add(UserstampsServiceProvider::new().resolve_using(move || Some(service_actor)));
    })
}
```

**How it works and pitfalls:** The resolver is registered per `Application` container by `UserId` type (`TypeId::of::<Uuid>()`). Make sure the resolver's return type `Option<Uuid>` matches the model's `user_id = Uuid` type; a resolver registered for `i64` does not supply IDs for a `Uuid` model.

## Pause userstamping during seeding or data backfills

**Goal:** Backfill or migrate rows without attributing automated changes to an interactive user or overwriting `updated_by`.

**Setup:** Use `Userstamps::without_userstamping` for a whole async block, or `model.stop_userstamping()` / `model.start_userstamping()` for a single model instance.

```rust
use laravel::model::create;
use laravel_rust_userstamps::{Userstamps, UserstampsModelExt as _};

async fn seed_and_backfill(mut existing: Post, actor_id: i64) -> laravel::Result<Post> {
    // Seed a row with NULL created_by and updated_by even inside an acting_as scope.
    let seeded = Userstamps::acting_as(
        actor_id,
        Userstamps::without_userstamping(create!(Post { title: "System seed" })),
    )
    .await?;
    assert_eq!(seeded.created_by, None);

    // Pause stamping for one instance only, then resume.
    existing.stop_userstamping();
    Userstamps::acting_as(actor_id, existing.update().title("Backfilled")).await?;
    existing.start_userstamping();

    Ok(seeded)
}
```

**How it works and pitfalls:** `without_userstamping` is scoped to its future and restores the previous state even if an error is returned or the future is dropped. `stop_userstamping()` stores a per-key flag in the active `laravel::Context`, so it affects only that `(model type, key)` within the current request or scope.
