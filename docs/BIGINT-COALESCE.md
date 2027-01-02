# Bigint COALESCE indexes

Accept int8 attributes in unique COALESCE expressions. The existing key
representation preserves 64-bit values and widens int4 fallback values.
Index definitions display the implicit bigint cast on the fallback.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in bigint_coalesce coalesce_unique index_discovery unique_indexes drop_columns replace_column dropped_columns column_rewrite inherited_columns primary_keys partition_conflict conflict_batch insert_returning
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

Fallback literals must fit int4. Inference of expression conflict targets
is tracked separately.
