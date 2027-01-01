# Set-returning INSERT targets

A single INSERT VALUES row can now project a top-level generate_series,
unnest, regexp_matches or regexp_split_to_table call alongside scalar
expressions. The parser lowers the target to a typed source with an
internal alias inaccessible to SQL. The existing INSERT SELECT executor
validates the target even when no rows are produced. It stages the batch
with the same defaults, RETURNING, conflict handling and partition routing
as other query inputs.

Multiple set-returning expressions in one row, nested generators,
subqueries in generated targets and prepared INSERT SELECT remain outside
this slice. A top-level set-returning function in standalone or multirow
VALUES, UPDATE assignments or RETURNING raises a context-specific error.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in insert_series hash_routing deep_partitions insert_paths insert_returning insert_subquery insert_arity insert_rules integer_series numeric_series timestamp_series zoned_series multirange_unnest
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The 36 new observations matched PostgreSQL under both WAL layouts,
including restart, rollback and atomic failure on a duplicate key. The
12 related suites passed. Lint passed, as did 512 Rust tests (six
ignored) and 26 Python tests.

The unchanged focused test_setup passed. The insert diff fell from
470 to 457 added and removed lines excluding headers. The hash-routing
block matches, and the first mismatch after line 595 is psql's call
to pg_get_partition_constraintdef. The insert_conflict diff remained
at 523 lines. Both files still fail.
