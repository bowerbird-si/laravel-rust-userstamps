# Changelog

All notable changes to this package. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow the package standards'
versioning rules: while the version is `0.x`, a minor release may break, a patch never does.

## [Unreleased]

## [0.4.1] - 2026-12-30

### Fixed

- Keep `updated_by` unchanged on a clean save, matching PHP Eloquent even when Laravel for Rust
  calls the updating hook with an empty change set.

## [0.4.0] - 2026-12-27

Requires `laravel-rust` 0.7 (was 0.5). The adapter also depends on `laravel-rust-http` 0.7 (was 0.5).

### Changed

- **Breaking:** requires `laravel-rust` 0.7 (was 0.5) and `laravel-rust-http` 0.7 (was 0.5).

### Migration from 0.3
Update your dependencies in `Cargo.toml`.
Before:

```toml
[dependencies]
laravel-rust = { version = "0.5", default-features = false, features = ["database-sqlite"] }
laravel-rust-userstamps = { version = "0.3", default-features = false, features = ["sqlite"] }
```

After:

```toml
[dependencies]
laravel-rust = { version = "0.7", default-features = false, features = ["database-sqlite"] }
laravel-rust-userstamps = { version = "0.4", default-features = false, features = ["sqlite"] }
```

If you use only `laravel-rust-userstamps-core`, update it to `"0.4"`. The core crate remains independent of Laravel.

## [0.3.0] - 2026-12-24

Requires `laravel-rust` 0.5 (was 0.4). The adapter also depends on `laravel-rust-http` 0.5 (was 0.4).

### Changed

- **Breaking:** requires `laravel-rust` 0.5 (was 0.4) and `laravel-rust-http` 0.5 (was 0.4).

### Added

- A Discord community badge, a "Questions and help" contact in the issue chooser and `SUPPORT.md`.

### Fixed

- The install lines and requirement lines in `README.md` and the guides name the current versions. The guides' notes about what Laravel for Rust does name 0.5 too; each was checked against 0.5 and holds there.

### Migration from 0.2

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = { version = "0.4", default-features = false, features = ["database-sqlite"] }
laravel-rust-userstamps = { version = "0.2", default-features = false, features = ["sqlite"] }
```

After:

```toml
[dependencies]
laravel-rust = { version = "0.5", default-features = false, features = ["database-sqlite"] }
laravel-rust-userstamps = { version = "0.3", default-features = false, features = ["sqlite"] }
```

If you use only `laravel-rust-userstamps-core`, update it to `"0.3"`. The core crate remains independent of Laravel.

## [0.2.0] - 2026-12-17

Requires `laravel-rust` 0.4 (was 0.3).

### Changed

- **Breaking:** requires `laravel-rust` 0.4 (was 0.3).
- Framework 0.4 compatibility: fix: adapt RequestGuard::user calls and impls to &mut Request.

### Migration from 0.1

Update your dependencies in `Cargo.toml`.

Before:

```toml
[dependencies]
laravel-rust = "0.3"
laravel-rust-userstamps = "0.1"
```

After:

```toml
[dependencies]
laravel-rust = "0.4"
laravel-rust-userstamps = "0.2"
```

If you use only `laravel-rust-userstamps-core`, update it to `"0.2"`. The core crate remains independent of Laravel.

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
