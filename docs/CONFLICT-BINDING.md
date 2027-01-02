# Conflict update name resolution

Bind SET and WHERE before inferring a unique index in both execution and EXPLAIN. Missing fields on EXCLUDED report the field error and source position even when the table has no matching index.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in constraint_conflict conflict_binding gist_exclusion gist_ranges conflict_layout row_assignment unique_attach update_transition coalesce_arbiter unique_pattern conflict_alias conflict_explain unique_only bigint_coalesce coalesce_unique index_discovery unique_indexes drop_columns replace_column dropped_columns column_rewrite inherited_columns primary_keys partition_conflict conflict_batch insert_returning
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

Verified on the combined 797 and 798 stack. All 26 differential suites and lint passed. Named constraints matched 16 observations and binding matched 18 observations per WAL layout. Upstream test_setup and insert passed unchanged. The insert_conflict output still differed by 185 lines.

## Limits

Conflict name resolution still has the expression limitations of UPDATE. Deferrable constraints remain unsupported.
