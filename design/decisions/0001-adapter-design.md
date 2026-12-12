# ADR 0001: Rust-first adapter design on Laravel for Rust 0.3

- **Date:** 2026-12-12
- **Status:** Accepted

## Context

`wildside/userstamps` 4.0.0 is an Eloquent trait relying on PHP dynamic properties, Eloquent's `SoftDeletes` trait, static `Auth::id()`, a static `Userstamps::$resolveUsingCallback`, `config('auth.providers.users.model')`, Eloquent global scopes, and `Blueprint::macro()`.

Laravel for Rust 0.3 has different static and runtime constraints:

1. `#[model(hooks)]` generates typed `Column<M, T>` constants and treats every non-relation field as a SQL column (no non-column instance field such as `$userstamping` on the struct).
2. `laravel::model::Hooks` exposes `creating(&mut Draft<Self>)`, `updating(&mut self, &Changes<Self>)`, and `deleting(&self)` (hard SQL `DELETE`); `laravel-rust` 0.3 has `Blueprint::soft_deletes()` but does not yet provide built-in `SoftDeletes` or `restoring` hooks.
3. `laravel::auth::Auth<U>` is a request extractor and is not readable from `laravel::context::Context` inside `Hooks`.
4. `laravel-rust` 0.3 requires at least one database driver feature (`database-postgres`, `database-mysql`, or `database-sqlite`) when `database` is enabled (`laravel/rust-framework#419`).

## Decision

1. **Split core and adapter crates:**
   - `laravel-rust-userstamps-core` has zero runtime dependencies and encodes all column validation, pure lifecycle stamping decisions (`plan_creating`, `plan_updating`, `plan_deleting`, `plan_restoring`, `plan_bulk_update`, `plan_bulk_delete`), `StampRecord`, `ActorResolver`, and `MigrationSpec`.
   - `laravel-rust-userstamps` integrates with `laravel-rust` 0.3 via `HasUserstamps`, `impl_userstamps!`, `userstamps_hooks!`, `UserstampsModelExt`, `UserstampsQueryExt`, `UserstampsBlueprintExt`, `UserstampsMiddleware<U>`, and `UserstampsServiceProvider`.
2. **Concurrency-safe scoping instead of process-global mutable statics:**
   - Custom application resolvers live in the `Application` container (`UserstampsServiceProvider::resolve_using`), isolating parallel `Application` instances in tests.
   - Active actors (`acting_as`, `with_user`, `guest`, `with_auth`, `UserstampsMiddleware`), temporary custom resolvers (`resolve_using`, `resolve_using_async`), and suppression scopes (`without_userstamping`, `without_userstamping_for`) use `tokio::task_local!` with lazy capture inside `async fn` so nested scopes compose reliably.
   - Imperative per-instance `stop_userstamping()` / `start_userstamping()` stores per-key flags as hidden values on the active `laravel::Context`, automatically isolated per request/scope and cleaned up when the context drops.
3. **First-class soft-delete, restore, and force-delete helpers:**
   - `UserstampsModelExt` provides `soft_delete()`, `restore()`, and `force_delete()`, and `UserstampsQueryExt` provides `without_trashed()`, `only_trashed()`, `update_with_userstamps()`, and `delete_with_userstamps()`, matching every PHP fixture across SQLite, PostgreSQL, and MySQL.
4. **Statically typed relationships (`relations.user_class` divergence):**
   - Models declare native `#[belongs_to(foreign_key = "...")]` (`BelongsTo<Option<User>>`) for eager loading and also get `find_creator::<U>()`, `find_editor::<U>()`, `find_destroyer::<U>()`, and query builders on `UserstampsModelExt`.
5. **Driver feature flags:**
   - `default = ["postgres"]`, plus `mysql` and `sqlite` feature flags forwarding to `laravel-rust/database-*`.
