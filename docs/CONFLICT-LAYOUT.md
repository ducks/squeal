# Conflict records on partition leaves

Routed ON CONFLICT updates bind target and EXCLUDED records in the target table's column order. Each record field reads its physical leaf column by name. Positional ROW expansion and RETURNING use the same mapping. Direct leaf writes retain the leaf order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in conflict_layout row_assignment unique_attach update_transition coalesce_arbiter unique_pattern conflict_alias conflict_explain unique_only bigint_coalesce coalesce_unique index_discovery unique_indexes drop_columns replace_column dropped_columns column_rewrite inherited_columns primary_keys partition_conflict conflict_batch insert_returning
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

The 16 observations matched PostgreSQL in each WAL layout, including restart. All 22 differential suites and lint passed. Upstream test_setup and insert passed unchanged. The insert_conflict output still differed by 197 lines.

## Limits

Whole-row RETURNING remains unsupported with routed conflict updates.
