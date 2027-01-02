# Partition key visibility

Literal inserts under SET ROLE require INSERT on the target. Failure details
expose partition key values when the role has SELECT on the failing relation
or all plain partition key columns. Expression keys require relation access.
Column grants persist through restart and appear in pg_attribute.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in partition_privileges table_grants init_privs role_membership schema_roles list_offset absolute_range insert_cte text_range character_list attach_range scalar_range_expression partition_constraints hash_routing insert_series deep_partitions partition_tree partition_keys partition_options partition_lookup partition_truncate partition_expression partition_layout list_remainder hash_partitions tuple_range
do
    python3 tests/$f.py || exit 1
done
focused_script=$(python3 -c 'import json; print(json.load(open("evidence/milestones/649-plain-heap.json"))["focused_script"])')
bash -c "$focused_script" bash target/debug/squeal
make lint
RUST_MIN_STACK=8388608 make test
```

All 36 observations matched per WAL layout. The other 25 differential suites,
lint, 522 Rust tests and 26 Python tests passed. Six Rust tests were ignored.
The focused upstream run passed test_setup. The insert differences fell
from 29 to 20 changed lines. insert_conflict still differs by 519 lines.

## Limits

Only named role SELECT grants support column lists. Arbitrary role-scoped
query execution and column grant options remain outside this slice.
