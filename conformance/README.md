# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
`wildside/userstamps` 4.0.0 on Illuminate Eloquent and SQLite, and writes the results to `fixtures/`.
Both this Rust port and the Go twin (`laravel-go-userstamps`) compare their behaviour against these
committed fixtures.

```text
conformance/
├── cases/       inputs, one case per scenario, each with a stable id
├── php/         the Composer project that pins wildside/userstamps 4.0.0
├── fixtures/    PHP's output, generated and committed, with provenance
└── generate.sh  the regeneration command named in parity.toml
```

## Fixture count rule

`[fixtures] count` in `parity.toml` equals the total number of case entries (`cases[].id`) across
all JSON files in `conformance/fixtures/`.

## Fixture format contract (for the Go twin and shared runners)

Every file in `conformance/fixtures/<group>.json` is a JSON object with:

- `generated_by`: provenance object (`generator`, `php`, and sorted `packages` map from Composer).
- `group`: the group name (`lifecycle`, `columns-and-resolver`, `relations`, `query-scope`, or
  `migrations`).
- `cases`: ordered list of `{ "id": "<group>:<slug>", "in": { ... }, "out": { ... } }` entries.

### Group schemas

- **`lifecycle` & `columns-and-resolver`**:
  - `in.model`: one of `standard`, `soft_deletes`, `custom_columns`, `null_columns`,
    `null_created_only`, `null_updated_only`, `null_deleted_only`, `uuid_soft_deletes`, or
    `defaults` (table whose stamp columns have SQL `DEFAULT 99`).
  - `in.steps`: ordered operations (`auth`, `resolver`, `create`, `create_stopped`, `update`,
    `stop_userstamping`, `start_userstamping`, `delete`, `restore`, `force_delete`).
  - `out`: `{ using_soft_deletes, columns: { created_by, updated_by, deleted_by }, steps: [...] }`.
    Each step records `op`, `is_userstamping`, and (for write steps) `exists_in_db`, `trashed`
    (in-memory `$model->trashed()` on `force_delete`; DB `deleted_at !== null` otherwise),
    `memory`, `db` (`null` after hard/force delete), and `trigger_deleted_by` on `force_delete`
    (captured by a SQLite `AFTER DELETE` trigger).
- **`relations`**:
  - `out`: `{ creator, editor, destroyer }`, each `null` or `{ id, name }`.
- **`query-scope`**:
  - `in.seed`: rows inserted before the bulk operation (with optional `soft_delete_as`).
  - `in.action`: `{ op, scope? ("default" | "with_trashed" | "only_trashed"), auth, resolver?, where_bar, set_bar? }`.
  - `out`: `{ affected, rows: [...], delete_audit?: [{ row_id, deleted_by }] }` (`delete_audit` is
    present whenever a hard delete fired the `AFTER DELETE` trigger).
- **`migrations`**:
  - `in`: `{ create: [...], alter: [...] }` naming Blueprint operations.
  - `out`: `{ columns: [{ name, type, nullable }] }` from SQLite `PRAGMA table_info` with lowercase
    type normalization (`integer` for `foreignId`, `varchar` for `foreignUuid` in Illuminate SQLite).

## Syncing fixtures from a follower repository (Go twin)

In the follower repository's `parity.toml`, pin `[fixtures] source` to a commit on this repository's
`main` branch (`github.com/bowerbird-si/laravel-rust-userstamps@<40-hex sha>:conformance/fixtures`),
set `[fixtures] path`, and run `scripts/kit parity sync`. Do not edit synced copies by hand.

## Regenerating

Regenerate in the pinned image (`[environment] image` in `parity.toml`), then compare:

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if the committed fixtures differ from what PHP generates
```

Never edit a fixture by hand. The `php-parity` skill describes cases, diffs and differences from PHP.
