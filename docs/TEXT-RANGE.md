# Single-column text RANGE partitions

A scalar text key uses typed range endpoints. Text bounds use database
byte ordering and half-open intervals. The engine checks existing rows
before attaching a branch or splitting a default range, binds inherited
keys in the destination layout and revalidates them on recovery.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in text_range partition_alter returning_tableoid character_list trigger_assignment partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The 32 observations matched per WAL layout, and 22 related suites and lint
passed. Unit tests passed 513 Rust and 26 Python cases with six Rust tests
ignored. Unchanged test_setup passed. insert still fails with 120 changed
lines, down from 160. The first mismatch is a writable WITH clause.
insert_conflict still fails with 521 changed lines.

## Limits

Custom collations and text expressions are outside this slice. The
existing bounded partition depth applies.
