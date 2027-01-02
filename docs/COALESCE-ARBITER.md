# Inferring integer COALESCE arbiters

Conflict targets carry the indexed expression along with the attribute.
Match both the key position and fallback against each unique index.
Compare a NULL input as the indexed fallback during a conflict probe,
including when both inputs are NULL. Preserve lower and plain key matching.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in coalesce_arbiter unique_pattern conflict_alias conflict_explain unique_only bigint_coalesce coalesce_unique index_discovery unique_indexes drop_columns replace_column dropped_columns column_rewrite inherited_columns primary_keys partition_conflict conflict_batch insert_returning
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 18 observations matched in each WAL layout. The other 17 suites
and lint passed. The unchanged focused run passed test_setup and insert.
The integer COALESCE conflict probe now matches. insert_conflict still
differs by 202 lines on the integrated base through 794.

## Limits

Only integer columns and int4 fallbacks are supported. Partial index
predicates require separate inference support.
