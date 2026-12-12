# Threat model

What `laravel-rust-userstamps` protects, who can attack or misuse it, and which controls enforce
each boundary.

## Assets

- **Audit attribution columns (`created_by`, `updated_by`, `deleted_by`)**: records identifying
  which authenticated user created, last modified, or soft-deleted a database row.
- **Stamping enforcement state**: whether userstamping is active or paused for a given request,
  task, model type, or model instance.
- **SQL schema and query identifiers**: custom column names supplied to `ColumnConfig`,
  `HasUserstamps`, and `UserstampsBlueprintExt`.

## Attackers and failure modes

1. **Authenticated user attempting to forge or erase attribution** by submitting `created_by`,
   `updated_by`, or `deleted_by` in HTTP payloads, or by presenting both an ambient browser
   session cookie and an API bearer token on a mixed-guard route.
2. **Concurrent or stale writers** holding a live model copy and issuing a second `soft_delete()`
   to overwrite an earlier deleter's `deleted_by`.
3. **Cross-context leakage** across nested HTTP requests, parallel `Application` instances,
   background queued jobs dispatched while stamping is paused, or different database connections
   sharing numeric primary keys.
4. **Untrusted or malformed column names** passed into dynamic `ColumnConfig` or `MigrationOp`
   builders.

## Threats and controls

| Threat | Control | Test |
| --- | --- | --- |
| Suppression leaks into queued jobs | Imperative suppression (`stop_userstamping`, `stop_userstamping_for`) is stored in non-serialized in-memory `laravel::context::once` memos, never in `laravel::context::add_hidden`, so `laravel::queue` payloads never carry suppression to workers | `tests/conformance_db.rs::suppression_does_not_leak_into_queued_jobs` |
| Outer custom resolver or actor bleeds into nested HTTP requests or nested `Application::scope` calls | `UserstampsMiddleware` and `UserstampsMiddlewareVia` always establish a fresh HTTP-boundary `ScopeState`; all scoped overrides record `origin_context` and are ignored whenever the active `Context` differs | `tests/conformance_db.rs::nested_request_and_app_scopes_are_isolated` |
| Wrong principal stamped on a mixed-guard route (ambient session cookie + `RequestGuard`) | `UserstampsMiddleware::via::<G>()` resolves `G` directly, never reads the session cookie, and replaces any outer `web` middleware scope with a fresh scope; on stateless routes `UserstampsMiddleware::<U>` maps other-type request guards to guest (`None`) | `tests/conformance_db.rs::mixed_guard_route_stamps_only_route_guard` |
| Stale second `soft_delete()` overwrites earlier `deleted_by`, or failed SQL mutates in-memory fields | `soft_delete()` guards `UPDATE` with `deleted_at IS NULL`, `restore()` guards with `deleted_at IS NOT NULL`, `force_delete()` runs pre-delete stamping and `DELETE` in one transaction, and all three apply in-memory updates only when `affected > 0` | `tests/conformance_db.rs::stale_soft_delete_and_restore_do_not_overwrite_stamps` |
| Non-null SQL column defaults fabricate an actor on guest creation | `creating()` writes explicit SQL `NULL` (`None`) for unfilled enabled stamp columns when no actor is resolved | `tests/conformance_db.rs::db_lifecycle_fixtures_match_php` (`lifecycle:create-guest-overrides-column-default`) |
| Same model ID suppressed on two different database connections | Instance suppression keys include `(TypeId::of::<M>(), connection_name, key_repr)`; missing key metadata never collapses to an empty-string key | `tests/conformance_db.rs::scoped_without_userstamping_and_per_instance_isolation` |
| SQL identifier injection via custom column names or manually constructed `MigrationOp` | `validate_column_name` restricts every column name to ASCII `[A-Za-z_][A-Za-z0-9_]*` (1..=64 bytes), enforced at `ColumnConfig::builder().build()`, `MigrationColumn::new`, `MigrationOp::validate()`, `UserstampsBlueprintExt::*_with`, `apply_userstamps_migration`, and model hook entrypoints | `crates/laravel-rust-userstamps-core/tests/conformance.rs::column_name_validation_and_error_paths` |
| Caller-supplied `created_by` / `deleted_by` in untrusted HTTP input | Preserving explicit creation and deletion stamps is required by `wildside/userstamps` parity; applications MUST exclude stamp columns from untrusted `#[derive(Fill)]` input structs (documented in `docs/security.md`) | Documented application boundary |

## Fuzzing note

This package does not parse untrusted binary formats, wire protocols, HTML, CSS, or arbitrary
unstructured input. All database values are bound as typed SQL parameters through `laravel::db`,
and custom column identifiers are validated by a fixed 1..=64 byte ASCII identifier predicate
(`validate_column_name`).

## Out of scope

- Compromised application code or database credentials with direct write access.
- Vulnerabilities in the host application's authentication provider, session storage, or custom
  `RequestGuard` implementation.
- Models that explicitly allow untrusted HTTP payloads to fill `created_by`, `updated_by`, or
  `deleted_by` fields.
