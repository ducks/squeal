# Destination table identities in INSERT RETURNING

The RETURNING parser and prepared projection track tableoid as a system
column. The result type is oid or regclass when cast. A partition route
records destination relation identities and restores input order as each
batch returns. User columns still come from the original target layout.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in returning_tableoid insert_returning character_list trigger_assignment partition_checks dropped_columns attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

The 21 observations matched on both WAL layouts, including raw OIDs
verified against each server's own pg_class. All 21 related suites and
lint passed. Unit tests passed 513 Rust and 26 Python cases with six Rust
tests ignored. The unchanged focused run passed test_setup. insert and
insert_conflict still fail with 192 and 521 changed lines respectively.
The outer writable WITH syntax still blocks the upstream RETURNING case.

## Limits

ON CONFLICT DO UPDATE and arbitrary expressions using tableoid in
RETURNING are unsupported. Returning rows from triggered leaves remains
unsupported. Writable WITH queries are outside this slice.
