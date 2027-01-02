# Explicit transaction isolation

BEGIN and START TRANSACTION store the requested mode in the transaction. SHOW transaction_isolation and current_setting report the active mode through savepoints and reset to read committed after transaction end. Only serializable blocks record predicate reads.

The database lock serializes sessions for the entire transaction. This prevents dirty reads and concurrent snapshot changes for every mode. The two-session wire test checks that readers block and see no rolled-back tuples. PostgreSQL can allow overlapping work that Squeal blocks.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in transaction_isolation transactions predicate_locks view_insert conflict_alias conflict_explain insert_returning conflict_batch partition_conflict
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

On base 26b32dc1 all nine suites and lint passed, including 68 differential observations per WAL layout and 10 transaction wire tests. Upstream test_setup and insert passed. The unchanged insert_conflict output still differed by 45 lines. The branch was moved forward to 52388aeb for integration with the conflict diagnostics, with combined verification recorded in slice 828.

## Limits

No MVCC or PostgreSQL-equivalent concurrency claim. SET TRANSACTION and changing session defaults remain unsupported.
