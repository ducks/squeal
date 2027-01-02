# Partial unique arbiters

Bind inference predicates using the target or its alias. A matching column set can use a partial unique index if all terms of the stored predicate follow from the inference condition. During execution both proposed and existing rows must satisfy that index's predicate. Stronger inference terms do not filter incoming values.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partial_arbiter integer_implication constraint_conflict conflict_binding gist_exclusion gist_ranges conflict_layout row_assignment unique_attach update_transition coalesce_arbiter unique_pattern conflict_alias conflict_explain unique_only bigint_coalesce coalesce_unique index_discovery unique_indexes drop_columns replace_column dropped_columns column_rewrite inherited_columns primary_keys partition_conflict conflict_batch insert_returning
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

Verified on the combined 799 and 800 stack. All 28 differential suites and lint passed. Partial predicates matched 17 observations and integer comparisons matched 25 per WAL layout. Upstream test_setup and insert passed unchanged. The insert_conflict output still differed by 163 lines.

## Limits

This inference handles structurally equal bound expressions and conjunctions. General predicate implication and expression simplification remain incomplete.
