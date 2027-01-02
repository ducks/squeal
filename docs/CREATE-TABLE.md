# Table persistence and partition options

Reject UNLOGGED creation in pg_temp, locate incompatible schemas by name, check partitioned inheritance and LIST key arity, and retain partition column positions through catalog binding.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in create_table_options partition_options partition_keys partition_expression partitioned_persistence temporary_like hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 25 table definition observations per WAL layout, six related suites and lint passed. Focused Squeal run pair-jjQBIu passed test_setup. The first unchanged create_table mismatch moved from line 42 to the set-returning function at line 185.

## Limits

The first remaining mismatch is an integer SQL set-returning function with a SELECT body. General partition expressions, bounds and operator classes remain incomplete.
