# Mixed partition moduli

Group leaves by modulus and compare each residue without allocating a map sized to the largest modulus. Check divisibility and conflicts across levels at declaration and recovery. Reject a hash default and non-partitioned parents before trying to interpret the bound.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in mixed_hash_partitions hash_routing hash_partitions partition_constraints partition_row_type range_bound_expressions typed_list_bounds list_bound_expressions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 26 mixed modulus observations per WAL layout, seven related suites and lint passed. Squeal run pair-qjdHbW passed test_setup and advanced create_table to temporary partition roots on line 640.

## Limits

Nested hash routing and general-purpose hash operator classes remain limited.
