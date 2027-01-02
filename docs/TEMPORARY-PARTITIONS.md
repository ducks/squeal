# Temporary partition trees

Keep temporary partition roots and their descendants in the session catalog and reject children that would cross between temporary and permanent catalogs. Check routed rows and restore the tree on rollback.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in temporary_partitions temporary_like temporary_set_queries partitioned_persistence mixed_hash_partitions hash_routing hash_partitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 27 temporary observations per WAL layout, eleven related suites and lint passed. Squeal run pair-dlxM0P passed test_setup. The first create_table mismatch advanced to varchar LIST keys at line 647.

## Limits

ON COMMIT actions other than preserving rows on explicit temporary partition roots are unsupported. General cross-catalog operations remain separate.
