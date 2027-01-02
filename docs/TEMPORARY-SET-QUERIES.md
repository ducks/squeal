# Temporary and persistent set operands

Two single-table arms can read a temporary table and a persistent relation from one transaction snapshot. The same snapshot borrowing used for joins gives each arm access to its own relation. Existing execution handles ordering, nulls and duplicates.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in temporary_set_queries temporary_like copy_data_scratch update_source_filter
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 22 comparisons per WAL layout matched. Four suites, lint and test_setup passed. The unchanged misc replay matched both EXCEPT ALL directions after text COPY.

## Limits

Only independent direct table operands with distinct unqualified names qualify. Nested cross-catalog set chains remain unsupported. Binary COPY and composite functions still differ in misc.
