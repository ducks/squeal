# Project attributes from row-returning SQL functions

A projected field of a row function adds a hidden table-function input. Function and attribute syntax select the same field. Ordinary stars still refer to the original input columns. The existing lateral executor handles whole-row arguments and multiplies inputs by their matching results.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in whole_row_functions row_filter_names row_target_projection row_filter_functions routine_column_types row_returning_sql overpaid_record
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

On the combined stack through 1041, 13 comparisons matched per WAL layout. All listed suites, lint and unchanged test_setup passed. The unchanged misc replay still differed on nested projections, row casts and a scalar lookup.

## Limits

One direct row function applies per projection. Grouped inputs, filters and independent sibling expansions are unsupported.
