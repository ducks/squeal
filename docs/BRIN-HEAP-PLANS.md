# Heap aggregate scan plans

Slice 684 plans filtered aggregates that read heap positions. The plan
uses the same BRIN probes as ordinary table scans. A candidate bitmap
selects page ranges before fetching the live row and attaching its TID.
Grouping rechecks the full predicate, including NULL tests. The sequential
path visits every tuple. Both paths emit rows in TID order and use the
same aggregate evaluator.

Plain EXPLAIN on this subset estimates scan costs from physical pages,
the fraction of candidate ranges, the summary size, and per-tuple CPU
charges. The estimates are Squeal's own and can differ from PostgreSQL.
The plan tests compare complete COSTS OFF text and query results against
PostgreSQL. For default EXPLAIN they check costs are present and the
reported scan corresponds to the requested strategy.

## Verification

Inside nix-shell with the pinned PostgreSQL installation and the
[focused runner](FILLFACTOR-UPDATES.md) from slice 675, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_heap_plans.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
make test-brin
bash /tmp/brin675.sh target/debug/squeal
```

All 70 differential observations matched under each WAL layout,
including a restart after updates and new inserts.

Lint, the BRIN differential suite and 504 server tests passed with six
ignored. In unchanged pair-jwmIL9 test_setup, tid, tidscan and
tidrangescan passed. The three BRIN files remain failing on this branch.

## Limits

Costed plans are restricted to filtered heap aggregates on one relation
with no GROUP BY, HAVING, ORDER BY, set operations or pagination.
The retained heap directory still requires inspection to choose candidate
tuples, and the cost estimate uses a six-byte input for the TID. It has
no distribution statistics for the rechecked fraction. This branch
predates the independent anonymous block and TID array changes.
