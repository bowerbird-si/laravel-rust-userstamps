# laravel-rust-userstamps

Rust port of [`wildside/userstamps`](https://github.com/mattiverse/Laravel-Userstamps): maintain `created_by`, `updated_by`, and `deleted_by` columns on Laravel for Rust models.

The package hooks into Laravel for Rust 0.3 model writes to record which user created, last updated, or soft-deleted each row, and clears `deleted_by` on restore. Use `laravel-rust-userstamps` for full model, query, middleware, and migration integration, or depend on `laravel-rust-userstamps-core` for the framework-free stamping rules alone.

| If you want to... | Read |
| --- | --- |
| Install the crate, run migrations, and stamp your first model | [Getting started](getting-started.md) |
| Configure custom columns, UUID keys, relations, and Blueprint helpers | [Models and migrations](models-and-migrations.md) |
| Wire HTTP middleware, live `Auth`, custom resolvers, and suppression scopes | [Resolvers and control](resolvers-and-control.md) |
| Follow end-to-end recipes for HTTP handlers, soft deletes, bulk writes, and seeding | [Cookbook](cookbook.md) |
| Map PHP `wildside/userstamps` calls and deliberate differences to Rust | [Migrating from PHP](migrating-from-php.md) |
| Diagnose common setup, driver feature, and stamping errors | [Troubleshooting](troubleshooting.md) |
| Review trust boundaries, isolation guarantees, and application rules | [Security](security.md) |

Community package, not affiliated with Laravel.
