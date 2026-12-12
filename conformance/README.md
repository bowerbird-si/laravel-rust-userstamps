# Conformance

PHP is the oracle. The pinned PHP project in `php/` runs every case in `cases/` through
`wildside/userstamps` 4.0.0 on Illuminate Eloquent and SQLite, and writes the results to `fixtures/`.
Both the Rust port and the Go twin compare their behaviour against these fixtures.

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

## Regenerating

Regenerate in the pinned image (`[environment] image` in `parity.toml`), then compare:

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if the committed fixtures differ from what PHP generates
```

Never edit a fixture by hand. The `php-parity` skill describes cases, diffs and differences from PHP.
