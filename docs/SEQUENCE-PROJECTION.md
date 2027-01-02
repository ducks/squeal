# Ordered nextval projections

Plan and execute the ordinary source columns with the requested sort and row count, then evaluate nextval through the active session for each selected row. Temporary and permanent calls share their respective standalone sequence state.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in sequence_projection temp_sequence prepared_sequence sequence_value_cases sequence_publication scoped_sequences indexed_ties btree_ordered_scan
do
    python3 tests/$f.py || exit 1
done
sed -e '/^CREATE INDEX onek2/d' -e '/^SQL$/i CREATE INDEX tenk1_unique2 ON tenk1 (unique2); CREATE INDEX tenk1_thous_tenthous ON tenk1 (thousand, tenthous);' -e 's/regress select$/regress limit tsrf/' scripts/focused-select.sh > /tmp/sqlimit909.sh
bash /tmp/sqlimit909.sh target/debug/squeal
make lint
```

All 28 comparisons matched per WAL layout. Temporary and prepared sequences, publication, scope, indexed ties, ordered scans, lint, test_setup and int8 passed. Focused limit and tsrf differed by 43 and 515 lines.

## Limits

This is a simple-query path for one nextval beside column targets, a single table, one column sort and LIMIT without OFFSET. The development replay supplies two ordinary indexes independently.
