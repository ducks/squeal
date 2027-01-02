# Multiple array GIN columns

Slice 720 tags each additional indexed column's posting keys with the
attribute position. The first column keeps the legacy encoding. Text
elements use the existing byte-accounted string key. Per-row duplicates,
NULL array elements, NULL arrays and empty arrays stay distinct across
columns. Validation binds its cached proof to every indexed column.
pg_index, index attributes and pg_get_indexdef expose all keys in order.

Containment and overlap now bind integer and text arrays and coerce
untyped constants. NULL elements cannot match each other. Predicate
execution still uses the ordinary evaluator and does not claim a GIN scan
plan. Multi-column definitions are limited to int4[], int8[] and text[].

## Reproduction

Run in nix-shell with the PostgreSQL 18.7 pin.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gin_array_columns.py
for t in gin_tsvector scalar_gin scalar_gin_storage unique_indexes
do
    python3 tests/$t.py || exit 1
done
make lint
RUST_MIN_STACK=8388608 make test
```

## Evidence

Both append and preallocated WAL matched 20 PostgreSQL observations each,
including rollback, restart, metadata, containment and overlap. All four
related suites passed, including the 30-script btree_gin run.
The new Rust unit verifies separate postings and detects changed column
references after validation. The suite passed 523 Rust and 26 Python
tests with six Rust tests ignored.
Lint passed.
