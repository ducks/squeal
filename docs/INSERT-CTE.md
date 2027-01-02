# Reading an INSERT through WITH

A nonrecursive WITH clause can expose INSERT RETURNING rows to a single
SELECT. The outer plan binds against the returned column descriptors
and optional labels before the insert executes. It reads the result once
from the transaction's working rows. A failure in either step aborts the
statement before publication.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in insert_cte with_insert values_cte recursive_cte text_range partition_alter returning_tableoid insert_returning character_list trigger_assignment partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The 23 observations matched per WAL layout. All 27 related suites and lint
passed. Unit tests passed 522 Rust and 26 Python cases with six Rust tests
ignored. Unchanged test_setup passed. insert still fails with 108 changed
lines, down from 120. Its first mismatch is an integer LIST expression.
insert_conflict still fails with 521 changed lines.

## Limits

This covers direct SELECT scans of a single INSERT in a session.
Temporary relations, joins, multiple CTEs, data-modifying consumers and
prepared statements using this form remain outside this slice.
