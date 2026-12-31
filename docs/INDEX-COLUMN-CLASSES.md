# Index class vectors

The default B-tree class for a user-defined range has input type anyrange.
GiST polygon and circle and SP-GiST polygon use distinct built-in classes.
The index catalog now emits these class OIDs without changing the join limit.

```sh
nix-shell --run 'cargo build --bin squeal && python3 tests/index_column_classes.py && make lint'
nix-shell --run 'bash /tmp/sqoprfull.sh target/debug/squeal'
```

Seven observations matched PostgreSQL 18.7. The local driver used the first
24 lines of parallel_schedule followed by opr_sanity. All 41 preceding files
passed. The index attribute comparison returned zero rows as expected with
54 indexes and 860 attributes. The earlier run hit the join limit after two
missing class IDs disabled equality probes. Other operator sanity queries
still differed, including validation of user-defined hash classes.
