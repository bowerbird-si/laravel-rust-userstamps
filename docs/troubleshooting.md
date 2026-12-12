# Troubleshooting

Common failure modes, error variants, and answers to recurring questions when integrating `laravel-rust-userstamps` with Laravel for Rust 0.3.

## `created_by` and `updated_by` stay `NULL` on writes

- **Symptom:** Creating or updating a model succeeds, but `created_by` and `updated_by` remain `None`.
- **Cause:** One of three things happened:
  1. No actor was bound in the current task (`UserstampsMiddleware::<User>::new()`, `Userstamps::acting_as`, `Userstamps::with_auth`, or `UserstampsServiceProvider::resolve_using`).
  2. The `UserId` type bound by the middleware or resolver (for example `u64`) does not match the model's `type UserId` (for example `i64`).
  3. The model struct is declared `#[model]` instead of `#[model(hooks)]`, or `Hooks` does not call `laravel_rust_userstamps::creating` / `updating`.
- **Fix:** Confirm `#[model(hooks)]` and `impl_userstamps!` are present, ensure `UserId` matches `User::Id` / the resolver's return type, and verify `UserstampsMiddleware` or `Userstamps::acting_as` wraps the call.

## `updated_by` did not change on `update()`

- **Symptom:** Calling `model.update().title("same").await?` as a different user leaves `updated_by` set to the previous user.
- **Cause:** Either no column value actually changed (both Eloquent and Laravel for Rust skip `updating` hooks when the change set is empty), no user was resolved (unauthenticated updates preserve `updated_by`), or `updated_by` was disabled via `updated_by = none` or `stop_userstamping()`.
- **Fix:** Ensure at least one column value differs from the current row and an active actor is resolved.

## `updated_by` is `NULL` after `create()` when `created_by = none`

- **Symptom:** A model with `created_by = none` and `updated_by = updated_by` gets `updated_by = None` on insert, while later updates populate `updated_by`.
- **Cause:** Matches `wildside/userstamps` 4.0.0 (`Creating::handle` returns early when `getCreatedByColumn()` is `null`).
- **Fix:** This is intentional parity with PHP. If you want `updated_by` populated on insert without a `created_by` column, set `updated_by` explicitly in `create!` or inside a custom `Hooks::creating` implementation.

## `UserstampsError::SoftDeletesDisabled`

- **Symptom:** `model.soft_delete().await` or `model.restore().await` returns an error with message `soft deletes are not enabled on this model`.
- **Cause:** The model implemented `HasUserstamps` with `USES_SOFT_DELETES = false` (for example `impl_userstamps!(Post, user_id = i64)` without `soft_deletes`) or returned `None` from `deleted_at_column()`.
- **Fix:** Add `deleted_at: Option<Timestamp>` (and `deleted_by: Option<Id>`) to the model and table, and declare `impl_userstamps!(Post, user_id = i64, soft_deletes)`.

## `UserstampsError::InvalidColumnName`

- **Symptom:** Building a `ColumnConfig`, calling `table.userstamps_with(...)`, or running a model hook returns `UserstampsError::InvalidColumnName`.
- **Cause:** A custom column name is empty, longer than 64 bytes, starts with a digit, or contains characters outside `[A-Za-z0-9_]`.
- **Fix:** Use a plain ASCII SQL identifier such as `alt_created_by`.

## Database driver compile error with `default-features = false`

- **Symptom:** Compiling `laravel-rust-userstamps` with `default-features = false` and no driver feature fails inside `laravel-rust-database`.
- **Cause:** Laravel for Rust 0.3 requires at least one database driver feature (`postgres`, `mysql`, or `sqlite`) when its `database` feature is active (`laravel/rust-framework#419`).
- **Fix:** Keep default features for PostgreSQL, or enable one driver feature explicitly: `default-features = false, features = ["sqlite"]` (or `["mysql"]`).

## Mid-handler `auth.login()` or `auth.logout()` is not reflected

- **Symptom:** A route handler behind `UserstampsMiddleware` calls `auth.login(&user).await?` and then creates a model, but `created_by` is `None`.
- **Cause:** `UserstampsMiddleware` snapshots the request's user before the handler runs.
- **Fix:** Wrap writes that follow `auth.login` or `auth.logout` in `Userstamps::with_auth(auth.clone(), ...)`.

## FAQ

### Does `stop_userstamping()` leak across requests or parallel tests?

No. `model.stop_userstamping()` stores a per-key hidden flag in the active `laravel::Context`, which is dropped when the request, command, job, or `app.scope` ends. `Userstamps::without_userstamping` uses a `tokio::task_local!` scope bound to its future.

### Can I use `laravel-rust-userstamps-core` without `laravel-rust`?

Yes. `laravel-rust-userstamps-core` has zero runtime dependencies and exports `ColumnConfig`, `plan_creating`, `plan_updating`, `plan_deleting`, `plan_restoring`, `plan_bulk_update`, `plan_bulk_delete`, `StampRecord`, `ActorResolver`, and `MigrationSpec`.
