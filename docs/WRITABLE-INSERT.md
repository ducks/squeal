# Writable WITH feeding INSERT

A single INSERT WITH query can feed its materialized rows into a second INSERT.
The outer SELECT reads the original transaction snapshot with a single working
source. Empty-input preparation validates the target and projections before
the producer runs. Both writes share one transaction and publish together.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in writable_insert returning_constant copy_stream trigger_writes trigger_assignment partition_privileges returning_whole returning_tableoid insert_returning insert_cte
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
```

All 16 observations matched per WAL layout on the integrated tree.
The stack through 743 passed lint, 35 differential suites, 522 Rust tests
and 26 Python tests. Six Rust tests were ignored. The focused unchanged
upstream run passed test_setup and insert. insert_conflict still differed
by 519 lines.

## Limits

Temporary tables, additional CTEs, consumer conflict handling and arbitrary
external consumer sources remain unsupported.
