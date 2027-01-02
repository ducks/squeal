# Conflict update scan order

ON CONFLICT updates append replacement tuples and corresponding CTIDs in the same order. Removing the prior tuple shifts later live slots, so each batch updates its affected-row references and transition table references on the affected leaf. This preserves duplicate-target detection and transition order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in transaction_isolation coalesce_arbiter drop_columns insert_series insert_subquery integer_list login_queries replace_column row_assignment unique_attach unique_only unique_partition unique_pattern conflict_heap_order transactions predicate_locks update_transition conflict_layout conflict_alias conflict_batch conflict_binding conflict_explain insert_returning view_insert view_check_option partial_arbiter integer_implication constraint_conflict partition_conflict ctid
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

On the integrated 827 and 828 stack all 30 suites and lint passed. The new heap-order suite matched 20 observations per WAL layout and transaction isolation matched 68. Unit tests passed with 527 Rust and 26 Python tests, 6 ignored. Upstream test_setup and insert passed unchanged. Only the EXPLAIN EXISTS hunk remained in insert_conflict, with 13 differing lines.

## Limits

Sequential order without ORDER BY remains implementation dependent. This change is limited to conflict updates and does not implement PostgreSQL MVCC or physical vacuum behavior.
