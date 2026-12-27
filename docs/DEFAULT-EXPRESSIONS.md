# Stored default expressions

Slice 011b119 renders column defaults for catalog discovery. The renderer
validates the stored expression against the column type, then prints its source
and explicit coercions. It skips assignment casts. For example, a double
precision column with a numeric default of `0.0` retains that spelling. A bigint
column with an integer constant of minus 31 prints `'-31'::integer`.

Literal output uses the engine's default formatting context. The renderer quotes
SQL strings and identifiers separately and looks up each sequence by its durable
identity. It uses the ordinary public search path. Missing sequences fail the
lookup. Reading defaults never advances a sequence, samples the transaction
clock, requests entropy, or applies deferred casts. A direct NULL constant is
distinguishable from a NULL under a cast or a call to `nextval(NULL)`.

Newly stored defaults distinguish `now()` from `CURRENT_TIMESTAMP` and
`uuidv4()` from `gen_random_uuid()`. Earlier catalogs retained one source for
each pair, so they render as `CURRENT_TIMESTAMP` and `gen_random_uuid()`.
Legacy `nextval(NULL)` entries are indistinguishable from typed NULL literals.
The renderer works from normalized defaults and cannot recover redundant casts
or original token spelling. Session-dependent formatting, arbitrary PostgreSQL
node trees and expressions outside the existing default grammar remain open.

## Checks

The captured SQL dump contains 707 inline defaults and 366 sequence assignments.
The engine test exercises representative declarations from those groups, quoted
names, signs, deferred errors and function spellings. It checks the expressions
before and after serializing the catalog, including unchanged sequence state.
A second test loads legacy source tags and verifies a missing sequence fails.

The 34 declarations in `default_expressions_preserve_source_types_and_deferred_steps`
were checked on an isolated PostgreSQL 18.7 instance. After creating the same
sequence and table, the following query returned the 33 expected expressions in
column order. PostgreSQL omitted the direct `DEFAULT NULL` column.

```sql
SELECT adnum, pg_get_expr(adbin, adrelid)
FROM pg_attrdef
WHERE adrelid = 'probe'::regclass
ORDER BY adnum;
```

```sh
nix-shell --run 'cargo test --bin squeal sql::engine::defaults'
nix-shell --run 'RUST_MIN_STACK=8388608 cargo test --bin squeal --quiet'
```

Eight focused tests passed. The full binary suite passed 403 tests with six
ignored. The 8 MiB stack was used after the default test thread stack overflowed
in `coalesce_binding_and_nesting_are_bounded` with Rust 1.99.1. These checks
cover stored expression rendering and catalog serialization. SQL integration,
WAL recovery and upstream scorekeeping are separate checks.
