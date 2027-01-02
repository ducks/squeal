# RANGE expression validation

Use the partition arithmetic parser for integer RANGE bounds. Reject invalid column references and subqueries before coercion, and check FROM and TO arity against the parent.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in range_bound_expressions typed_list_bounds range_substring list_bound_expressions partition_key_domains partition_row_pruning partition_row_type partition_expression partition_expression_checks partition_ordering partition_btree_classes partition_keys partition_constraints deep_partitions hash_partitions
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqct.sh
echo 'regress test_setup create_table' >> /tmp/sqct.sh
bash /tmp/sqct.sh target/debug/squeal
make lint
```

All 30 RANGE observations per WAL layout, fourteen related suites and lint passed after rerunning the checks in a fresh shell. Squeal pair-SEZkNQ passed test_setup and advanced create_table to the mixed hash moduli at line 599.

## Limits

Bounded integer arithmetic and supported text endpoints remain the only computed range inputs. Hash partition bounds with multiple moduli still require separate validation.
