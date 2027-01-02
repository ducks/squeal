# BRIN inclusion summaries

Slice 713 indexes inet, cidr, int4range, numrange and box values alongside
ordered keys. Each page range retains up to 32 distinct values per inclusion
key. The 33rd value discards the list and makes all non-null probes on that
range candidates until rebuild. This differs from PostgreSQL's bounding
union representation. Nullness stays exact. Pending ranges are always
candidates, and every candidate undergoes a heap recheck.

Only supported strategies on a column and constant use the summaries.
Network inclusion, range membership and box containment use the same
operators as a heap scan. A scalar evaluation error during pruning defers
the decision to the heap.

## Evidence

In nix-shell with the [focused runner](BRIN-INTEGERS.md) restricted to
test_setup and brin, run the following commands.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_inclusion.py
sed 's/test_setup brin brin_bloom brin_multi/test_setup brin/' /tmp/brin655.sh >/tmp/brin712.sh
bash /tmp/brin712.sh target/debug/squeal
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. All 60 observations matched PostgreSQL 18.7 in both WAL
layouts, including plans, maintenance, saturation and recovery. The
saturation check compares counts because Squeal's heap estimate for
inet can put rows on different pages. In pair-XrbFE3 test_setup passed
and the main mixed BRIN index built. The upstream brin file still
fails on mixed comparison plans, CIDR plan rendering, concurrent
reindex, expression keys and the missing create_index prerequisite.

The binary suite had 507 passes, 6 ignored and the inherited failure in
snapshot_budget_counts_only_referenced_tables_and_checks_before_retention.
This branch predates the portal budget fix in slice 715.
