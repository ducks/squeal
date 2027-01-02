# SQL functions in partition definitions

Use the existing integer set-returning executor for single SELECT targets with the same arithmetic and parameter restrictions as VALUES rows. Permit random() inside scalar SQL function expressions using the execution context.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_sql_functions values_functions random_functions routine_storage create_table_options
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 16 SQL function observations per WAL layout, four related suites and lint passed. Squeal pair-AaOhTS passed test_setup and advanced create_table to rejection of the set-returning key.

## Limits

The integer set-returning subset is one integer input and integer expressions without relation sources. Writable routines and general SQL bodies remain separate. The next create_table mismatch is validation of a set-returning partition expression.
