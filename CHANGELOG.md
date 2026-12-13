# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.1.1] - 2026-12-13

### Added

- Add `UserstampsModelExt::force_delete_with_actor` for unambiguous per-delete `deleted_by` overrides when the persisted stamp is null.

### Fixed

- Publish the single-use request guard's principal to downstream Laravel authentication and policies, including when earlier middleware cached a session user of the same type.
- Apply context-local suppression toggles even when concurrent callers initialize the context's state at the same time.
- Preserve `0.1.0` `force_delete()` explicit `deleted_by` override semantics on live models while ignoring stale pre-restore `deleted_by` on trashed copies.
- Capture (and lock on PostgreSQL/MySQL) bulk hard-delete targets before stamping. On SQLite, report only rows actually deleted on the builder's own connection, excluding trigger writes and rows skipped by a delete trigger.

## [0.1.0] - 2026-12-12

Requires `laravel-rust` 0.3.

### Added

- Framework-free `laravel-rust-userstamps-core` crate implementing `wildside/userstamps` 4.0.0 stamping rules, column name validation, `StampRecord`, `ActorResolver`, and migration specifications.
- Laravel for Rust 0.3 adapter (`laravel-rust-userstamps`) with `HasUserstamps`, `impl_userstamps!`, `userstamps_hooks!`, `UserstampsModelExt` (`soft_delete`, `restore`, `force_delete`, per-instance toggle, and `creator`/`editor`/`destroyer` lookups), `UserstampsQueryExt` (`without_trashed`, `only_trashed`, `update_with_userstamps`, `delete_with_userstamps`), and `UserstampsBlueprintExt` (all 8 Blueprint macros plus custom-column variants).
- Concurrency-safe, context-bound `Userstamps` scopes (`acting_as`, `with_user`, `guest`, `with_auth`, `resolve_using`, `resolve_using_async`, `without_userstamping`, `with_userstamping`), `UserstampsMiddleware<U>`, `UserstampsMiddleware::via::<G>()`, `UserstampsMiddleware::authenticate_via::<G>()`, and container-isolated `UserstampsServiceProvider`.
- 60 PHP parity fixtures generated from `wildside/userstamps` 4.0.0 on Illuminate 13, verified across SQLite, PostgreSQL, and MySQL.
- User documentation, cookbook recipes, migration guide, security guide, threat model, and runnable quick-start example.
