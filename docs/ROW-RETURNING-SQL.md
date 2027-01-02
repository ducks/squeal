# Construct table rows from SQL function projections

A SQL function can return one composite built from scalar expressions. The binder maps expressions to fields by position and checks them against the declared row descriptor. Named arguments and positional parameters use the same scalar evaluator. The staged row type and routine persist across restart.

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

On the combined stack through 1041, 12 comparisons matched per WAL layout. All listed suites, lint and unchanged test_setup passed. The unchanged misc replay still differed on nested projections, row casts and a scalar lookup.

## Limits

Return lists require matching arity and supported implicit field conversions. General assignment conversions and table scans remain outside this slice.
