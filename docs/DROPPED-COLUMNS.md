# Stable attribute numbers after column changes

Dropping a heap column compacts each stored row and the logical slots used
for indexes and null checks. A sorted list of dropped attributes preserves
the original physical numbering, length, alignment, storage, collation and
pass-by-value metadata. New columns append after all historical slots.
Restart validates the slot ordering, bounds and layout fields.

ALTER TABLE accepts an omitted COLUMN keyword for DROP and ADD. The ADD
operation stages a NOT NULL constraint with the column and checks existing
rows before publishing. Adding columns to a partition root propagates the
schema through descendants and rebuilds inheritance mappings.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in dropped_columns column_rewrite rewrite_unique copy_match typed_tables alter_not_null inheritance inherited_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 57 dropped-column observations matched per WAL layout. The 23 related
suites passed, as did lint and 512 Rust and 26 Python unit tests with six
Rust tests ignored. The unchanged focused run passed test_setup. insert
still fails with 221 changed lines, down from 283. The first difference
is adding a named CHECK to a partition root. insert_conflict still fails
with 521 changed lines.

## Limits

Historical layouts cannot be reconstructed from older checkpoints that
already compacted rows without retaining dropped attributes. A table may
have at most 1600 historical and live attributes together. Dropping an
inherited column or the last live column, removing column grants,
stable numbering for column comments on tables with dropped attributes,
and multiple ALTER actions in one command remain unsupported.
