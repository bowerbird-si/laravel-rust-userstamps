# Migrating from PHP

Map `wildside/userstamps` 4.0.0 traits, constants, relationships, query macros, and Blueprint helpers to `laravel-rust-userstamps` on Laravel for Rust 0.3.

## PHP-to-Rust mapping

| PHP (`wildside/userstamps` 4.0.0) | Rust (`laravel-rust-userstamps`) |
| --- | --- |
| `use Mattiverse\Userstamps\Traits\Userstamps;` | `#[model(hooks)]` + `impl_userstamps!(Model, user_id = i64)` (or manual `HasUserstamps` + `Hooks`) |
| `use SoftDeletes, Userstamps;` | `impl_userstamps!(Model, user_id = i64, soft_deletes)` + `UserstampsModelExt` |
| `const CREATED_BY = 'alt_created_by';` | `created_by = alt_created_by` in `impl_userstamps!` (or `HasUserstamps::created_by_column`) |
| `const UPDATED_BY = null;` | `updated_by = none` in `impl_userstamps!` (or returning `None`) |
| `$model->creator` / `editor` / `destroyer` | `#[belongs_to(foreign_key = "...")]` (`BelongsTo<Option<User>>`) or `find_creator` / `find_editor` / `find_destroyer` |
| `$model->stopUserstamping()` / `startUserstamping()` / `isUserstamping()` | `model.stop_userstamping()` / `start_userstamping()` / `is_userstamping()`, or `Userstamps::without_userstamping(...)` |
| `Model::usingSoftDeletes()` | `Model::using_soft_deletes()` |
| `Userstamps::resolveUsing($cb)` | `UserstampsServiceProvider::new().resolve_using(...)` or `Userstamps::resolve_using(..., future)` |
| `Userstamps::getUserId()` | `Userstamps::get_user_id::<Id>().await?` |
| `$query->updateWithUserstamps($values)` | `query.update_with_userstamps(values! { ... }).await?` |
| `$query->deleteWithUserstamps()` | `query.delete_with_userstamps().await?` |
| `$table->userstamps()` | `table.userstamps()` (`UserstampsBlueprintExt`) |
| `$table->userstampSoftDeletes()` | `table.userstamp_soft_deletes()` |
| `$table->dropUserstamps()` | `table.drop_userstamps()` |
| `$table->dropUserstampSoftDeletes()` | `table.drop_userstamp_soft_deletes()` |
| `$table->userstampsUuid()` | `table.userstamps_uuid()` |
| `$table->userstampsUuidSoftDeletes()` | `table.userstamps_uuid_soft_deletes()` |
| `$table->dropUserstampsUuid()` | `table.drop_userstamps_uuid()` |
| `$table->dropUserstampsUuidSoftDeletes()` | `table.drop_userstamps_uuid_soft_deletes()` |

## Before and after

PHP:

```php
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;
use Mattiverse\Userstamps\Traits\Userstamps;
use Mattiverse\Userstamps\Userstamps as UserstampsConfig;

class Post extends Model
{
    use SoftDeletes, Userstamps;

    const CREATED_BY = 'alt_created_by';
    const UPDATED_BY = 'alt_updated_by';
    const DELETED_BY = 'alt_deleted_by';
}

UserstampsConfig::resolveUsing(fn () => auth()->id());

$post = Post::create(['title' => 'Hello']);
$post->update(['title' => 'Edited']);
$post->delete();
$post->restore();
```

Rust:

```rust
use laravel::model::{BelongsTo, create, model};
use laravel::time::Timestamp;
use laravel_rust_userstamps::{
    Userstamps, UserstampsModelExt as _, impl_userstamps,
};

#[model(table = "posts", hooks)]
pub struct Post {
    pub id: i64,
    pub title: String,
    pub alt_created_by: Option<i64>,
    pub alt_updated_by: Option<i64>,
    pub alt_deleted_by: Option<i64>,
    pub deleted_at: Option<Timestamp>,
    #[belongs_to(foreign_key = "alt_created_by")]
    pub creator: BelongsTo<Option<User>>,
}

impl_userstamps!(
    Post,
    user_id = i64,
    created_by = alt_created_by,
    updated_by = alt_updated_by,
    deleted_by = alt_deleted_by,
    deleted_at = deleted_at,
);

async fn run(actor_id: i64) -> laravel::Result<()> {
    let mut post = Userstamps::acting_as(actor_id, create!(Post { title: "Hello" })).await?;
    Userstamps::acting_as(actor_id, post.update().title("Edited")).await?;
    Userstamps::acting_as(actor_id, post.soft_delete()).await?;
    Userstamps::acting_as(actor_id, post.restore()).await?;
    Ok(())
}
```

## Deliberate differences

- **Statically typed user model (`relations.user_class`):** PHP reads `config('auth.providers.users.model')` in `Userstamps::getUserClass()` to locate the user model at runtime. In Rust, `BelongsTo<Option<User>>` relations and `find_creator::<User>()` / `find_editor::<User>()` / `find_destroyer::<User>()` are statically typed on your user model struct (`U: Model`).

## Migration traps

- **Wire authentication explicitly:** Laravel for Rust 0.3 does not expose `Auth::id()` inside `Hooks::creating` or `Hooks::updating` without a request. Attach `UserstampsMiddleware::<User>::new()` to your routes, use `Userstamps::with_auth` after mid-handler `auth.login`/`auth.logout`, or wrap non-HTTP writes in `Userstamps::acting_as`.
- **Call `soft_delete()` instead of `delete()`:** In Laravel for Rust 0.3, `model.delete()` always issues a hard SQL `DELETE`. Use `model.soft_delete().await?`, `model.restore().await?`, and `model.force_delete().await?` from `UserstampsModelExt`, and filter queries with `.without_trashed()` or `.only_trashed()`.
- **Match the resolver ID type:** PHP accepts mixed values (such as a string in an integer SQLite column). Rust checks the column type at compile time, so register `resolve_using` with the exact `UserId` type your model declares (`i64`, `Uuid`, `String`, etc.).
- **Null `created_by` skips `updated_by` on create:** Preserving PHP 4.0.0's `Creating::handle` early return, setting `created_by = none` skips stamping both `created_by` and `updated_by` on `create`. Subsequent `update` calls still stamp `updated_by`.
