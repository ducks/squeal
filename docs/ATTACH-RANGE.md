# Range attachments and reordered trees

ALTER TABLE ATTACH PARTITION accepts the same range endpoints as
CREATE TABLE PARTITION OF. Scalar integer LIST and multi-value text LIST
attachments use the same bound parser. A branch can already contain rows
in attached descendants. The operation checks them against every new
ancestor bound in a staged catalog before publishing the attachment.

Each edge records the child slots in parent column order. During routing,
the engine remaps values at each step. Direct writes and recovery instead
bind all ancestor keys directly to the target columns by name and type.
A default branch may itself be partitioned. Adding another partition checks
the existing default descendants in their own physical layouts. A NOT NULL
failure on a stricter leaf identifies the leaf and displays values in the
original target order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 61 attachment observations matched on each WAL layout. All 15 related
suites and lint passed. The unit run passed 512 Rust and 26 Python tests
with six Rust tests ignored. The unchanged focused run passed test_setup.
insert and insert_conflict still fail, with changed lines reduced from
338 to 283 and 523 to 521 respectively. The first remaining insert mismatch
is ALTER TABLE DROP without COLUMN at expected output line 620.

## Limits

Attachment requires a newer child relation and an unindexed parent without
CHECK constraints. This keeps the stored inheritance graph acyclic. The
existing limit of eight routing levels applies. Reordered foreign keys,
nested hash partitions, ATTACH DEFAULT and partitioned index construction
on attachment remain outside this slice.
