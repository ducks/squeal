# Domain dependencies on partition keys

Treat the complete partitioned table as a dependent of domains used in its key columns. Apply the existing staged table drop path for cascade, including descendant cleanup, before emitting notices.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_key_domains domain_column_cascade domain_range_subtype int_domain partition_sql_key partition_row_pruning partition_row_type create_table_options
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 26 domain observations per WAL layout, seven related suites and lint passed. Squeal pair-acnvFJ passed test_setup and advanced create_table to quoted LIST values at line 424.

## Limits

The ordinary column cascade path retains its previous limits. Scoped partition domain cascades remain unsupported.
