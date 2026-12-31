# B-tree expressions on named composite fields

An ordinary B-tree expression can read integer or Boolean fields from
a named composite column. Integer remainder uses the existing SQL
arithmetic evaluator. Comparisons retain NULL behavior for missing
rows and fields. A zero divisor raises 22012 and aborts creation or
the attempted write.

Index construction and catalog validation capture the table's row-type
descriptors for subsequent key maintenance. These descriptors are charged
to the index budget and reconstructed from the catalog on recovery.
The SQL expression remains the persisted key definition. The same
binding rules give pg_attribute the result type and pg_index the
corresponding default B-tree class and collation.

This slice does not extend unique indexes, partial predicates on
composites, arbitrary functions or planner use of expression indexes.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && make lint'
TMPDIR=/tmp nix-shell --run 'python3 tests/composite_index.py && python3 tests/expression_index_storage.py && python3 tests/scoped_composites.py'
TMPDIR=/tmp nix-shell --run 'bash /tmp/sqstats.sh target/debug/squeal'
```

All 26 focused comparisons and 59 existing composite comparisons per
WAL layout matched PostgreSQL 18.7 through restart. The focused test
also compares checkpoint index positions with PostgreSQL ordering.
The expression index corruption suite passed. In the paired upstream
test_setup and stats_import run, the first Boolean index was built
successfully. The clone still failed on schema-qualified LIKE, and
attribute statistics were unsupported on this branch. No additional
whole regression file pass is claimed.
