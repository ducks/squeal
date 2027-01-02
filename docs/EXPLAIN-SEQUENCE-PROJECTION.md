# Ordered nextval plans

Resolve the sequence through session lookup without advancing it. Use the ordinary input plan to place the volatile projection on an ordered scan or above a sort.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in explain_sequence_projection sequence_projection explain_project_set temp_sequence prepared_sequence sequence_value_cases sequence_publication scoped_sequences indexed_ties btree_ordered_scan
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 20 comparisons matched per WAL layout. Related sequence, projection and index comparisons, lint, test_setup and int8 passed. Focused limit and tsrf differed by 20 and 515 lines.

## Limits

Only supported single-target nextval projections in verbose cost-free text plans are covered. The development replay supplies two ordinary indexes independently.
