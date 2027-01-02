# Direct view inserts

Stored view attributes retain their source and ordinal. The VALUES writer verifies that every attribute maps to the corresponding base column without a filter, then writes against the current table identity. Conflict qualifiers preserve the view name or target alias and EXPLAIN describes the base-table plan.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in view_insert view_check_option partial_arbiter integer_implication conflict_layout constraint_conflict conflict_binding conflict_alias conflict_explain conflict_batch insert_returning view_reads view_subqueries materialized_views
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

Verified on the combined 825 and 826 stack. Each new suite matched 17 observations per WAL layout. All 14 suites and lint passed with the local Discourse fixture in evidence/runs/20261202-discourse-capture. Upstream test_setup and insert passed unchanged. The insert_conflict output still differed by 133 lines.

## Limits

Only direct identity projections are accepted. Prepared view inserts, system column returns, switched roles, filtered and nested views remain unsupported.
