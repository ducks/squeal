# CHECK constraints on partitioned tables

Adding a named check on an existing partition tree binds its expression
against each table and validates all rows before publishing the change.
Inherited checks have their own constraint identity and attribute numbers.
The root owns the definition and a drop there removes each inherited copy.
Recovery checks the parent definition and child constraint identity.

A routed insert evaluates checks on its leaf, after choosing a destination.
Constraint errors name that leaf and display the row in target column order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_checks check_storage dropped_columns column_rewrite rewrite_unique copy_match typed_tables alter_not_null inheritance inherited_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 43 CHECK observations matched each WAL layout, the 25 related suites
and lint passed, and 512 Rust and 26 Python tests passed with six Rust tests
ignored. The unchanged focused run passed test_setup. insert still fails
with 215 changed lines, down from 221. Its first mismatch is a PL/pgSQL
assignment to NEW.b in a BEFORE INSERT trigger. insert_conflict still
fails with 521 changed lines.

## Limits

This covers named, validated checks on existing trees. Creating or attaching
new partitions under a checked parent, merging independently declared
identical checks and propagating checks through ordinary inheritance are
outside this slice.
