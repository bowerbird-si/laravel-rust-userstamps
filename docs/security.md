# Security

Trust boundaries, isolation guarantees enforced by `laravel-rust-userstamps`, and controls the host application must still apply.

## What the package enforces

- **HTTP boundary isolation:** `UserstampsMiddleware` and `UserstampsMiddlewareVia` always establish a fresh userstamps scope at the HTTP boundary. Outer task-local actor overrides, custom resolvers, or suppression scopes cannot leak into nested requests or override the inner application's `UserstampsServiceProvider`.
- **Context-bound scopes:** Scoped helpers (`acting_as`, `with_user`, `guest`, `with_auth`, `resolve_using`, `without_userstamping`) are bound to the `laravel::Context` active when they start. Entering a different `Application::scope`, request, or queued job ignores the outer scope.
- **No queue leakage of suppression:** `model.stop_userstamping()` and `Userstamps::stop_userstamping_for::<M>()` store suppression in non-serialized in-memory `laravel::context::once` memos, never in `laravel::context::add_hidden`. Dispatched background jobs never inherit paused stamping state.
- **State-guarded soft delete and restore:** `soft_delete()` guards its SQL `UPDATE` with `deleted_at IS NULL`, `restore()` guards with `deleted_at IS NOT NULL`, and both check affected rows before mutating in-memory fields. A stale copy held by a second caller cannot overwrite the original deleter's `deleted_by`.
- **Explicit `NULL` on guest creation:** When no actor is resolved on `create`, `creating()` writes explicit SQL `NULL` values so non-null database column defaults cannot fabricate an actor ID.
- **SQL identifier validation:** Every custom column name in `ColumnConfig`, `MigrationOp::validate()`, `UserstampsBlueprintExt::*_with`, `apply_userstamps_migration`, and model hooks must match ASCII `[A-Za-z_][A-Za-z0-9_]*` (1 to 64 bytes) or fail with `UserstampsError::InvalidColumnName`.

## What your application must still do

- **Exclude stamp columns from untrusted input structs:** Matching `wildside/userstamps` 4.0.0 parity, explicit non-`None` `created_by`, `updated_by`, and `deleted_by` values provided before create or soft delete are preserved. Never include `created_by`, `updated_by`, or `deleted_by` in `#[derive(Fill)]` structs populated from HTTP request bodies.
- **Use `UserstampsMiddleware::authenticate_via::<G>()` (or `via::<G>()`) on `RequestGuard` routes:** On a `web` route protected by a `RequestGuard` `G` (especially stateful guards where a browser may also send an ambient session cookie), attach `UserstampsMiddleware::authenticate_via::<G>()` so authentication and stamping share one `G::user` evaluation and never fall back to the session user. On stateless API routes already protected by `Authenticate::via::<G>()`, `UserstampsMiddleware::via::<G>()` reuses the cached authenticated principal without calling `G::user` a second time.
- **Filter bulk updates explicitly:** `Builder::update_with_userstamps` and `Builder::delete_with_userstamps` operate on the exact rows matched by the query. Chain `.without_trashed()` when soft-deleted rows must be excluded.
- **Re-bind actors in spawned tasks:** Plain `tokio::spawn` tasks do not inherit `tokio::task_local!` actor bindings. Wrap writes inside spawned tasks with `Userstamps::acting_as(...)` or `Userstamps::with_user(...)`.
- **Use `Userstamps::with_auth` after mid-handler login or logout:** `UserstampsMiddleware` resolves the user once before the handler runs. Wrap writes that follow `auth.login(&user)` or `auth.logout()` in `Userstamps::with_auth(auth.clone(), ...)`.

## Reporting vulnerabilities

See the [security policy](../SECURITY.md) for how to report a vulnerability privately and the [threat model](../design/threat-model.md) for the full threat analysis.
