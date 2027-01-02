# Consecutive DROP COLUMN actions

The parser preserves a bounded list of column names. Apply each drop against
the staged schema and publish together. Shift surviving primary key positions
including payload slots each time the compact row changes, keeping physical
attribute numbers stable.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in drop_columns replace_column dropped_columns column_rewrite inherited_columns primary_keys partition_conflict conflict_batch insert_returning
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 17 observations matched per WAL layout. The integrated 777 and 778
tree passed lint and all 13 differential suites. The unchanged focused run
passed test_setup and insert. insert_conflict went from 412 to 396 differing
lines.

## Limits

Dropping primary key columns or included payloads remains unsupported.
The action list may finish with one ADD COLUMN.
