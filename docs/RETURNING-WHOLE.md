# Whole-row INSERT RETURNING

Unqualified target names and aliases resolve to columns first, then to the
whole target row. Record construction follows projection of generated values
and precedes remapping to the physical partition layout.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in returning_whole returning_tableoid insert_returning partition_privileges list_offset absolute_range insert_cte
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 20 observations matched in each WAL layout. Six related suites and lint
passed. The focused run passed test_setup and reduced insert from 20 to 8
changed lines. insert_conflict still differs by 519 lines.

## Limits

The protocol describes these records as record. Individual relation composite
type OIDs, conflict-update records and row-dependent RETURNING through routed
triggers remain outside this slice.
