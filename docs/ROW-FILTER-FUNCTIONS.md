# Execute SQL table functions with a text equality filter

A single-argument function returning SETOF a table row can filter that table by a text parameter, composite field or source column. The plan reads a shared immutable row snapshot and enforces row and byte bounds. Column references take precedence over unqualified arguments.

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

On the combined stack through 1041, 21 comparisons matched per WAL layout. All listed suites, lint and unchanged test_setup passed. The unchanged misc replay still differed on nested projections, row casts and a scalar lookup.

## Limits

One direct table scan is supported. Overloads, role switching, foreign, partitioned and inheritance-parent sources remain outside this path.
