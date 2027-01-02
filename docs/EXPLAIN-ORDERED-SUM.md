# Verbose ordered aggregate plans

Use the selected index-only grouped sum path to render Limit and GroupAggregate outputs. Show the grouping key even when hidden from the result, and resolve repeated aggregate references through the shared sum slot.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in explain_ordered_sum ordered_sum explain_floating_casts explain_project_set explain_sequence_projection btree_ordered_scan btree_dedup btree_in indexed_ties partial_index_only interval_btree ordered_aggregates
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 13 comparisons matched per WAL layout. All 13 suites, lint, test_setup, int8 and focused limit passed. Upstream tsrf still differed.

## Limits

The verbose printer covers the supported ordered sum plan. The focused replay supplies two indexes independently, without running the full create_index prerequisite.
