# Absolute-value RANGE keys

An integer RANGE expression may use abs on an int4 column. The key is
evaluated with overflow checking for both routed and direct inserts.
The persisted expression distinguishes a function from the existing
numeric offset representation. Earlier integer offsets still deserialize.

The parser reports the offending endpoint value after MINVALUE or
MAXVALUE. Recovery independently checks the stored endpoint sequence.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in absolute_range insert_cte text_range partition_alter returning_tableoid character_list trigger_assignment partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 29 observations matched per WAL layout, 24 related suites and lint
passed. Unit tests passed 522 Rust and 26 Python cases with six Rust tests
ignored. Unchanged test_setup passed. insert still fails with 39 changed
lines, down from 108. The first mismatch is LIST partitioning by an
integer sum. insert_conflict still fails with 521 changed lines.

## Limits

The function argument must be an int4 column. Arbitrary expression
trees, user-defined functions and unique constraints on expression keys
remain unsupported.
