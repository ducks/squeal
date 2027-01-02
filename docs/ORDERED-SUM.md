# Ordered grouped sums

Store compact nullable integer pairs with complete two-column btrees in default order. Account for their memory during writes and rebuild them during recovery. Use a single aggregate state per group when the index covers the grouping and sum argument and supplies the requested order.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in ordered_sum btree_ordered_scan btree_dedup btree_in indexed_ties partial_index_only interval_btree ordered_aggregates
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 25 comparisons matched per WAL layout. All eight suites, lint, test_setup and int8 passed. Focused limit and tsrf still differ in plans and set-returning support.

## Limits

Only single-key ascending groups with a bounded result, int2 or int4 input and unfiltered SUM are eligible. The development replay supplies two ordinary indexes independently.
