# Text pattern range comparisons

Slice 426 records the text_pattern_ops btree class for user ranges
under default or C collation. pg_range exposes the subtype operator
class using the OIDs from the PostgreSQL 18.7 bootstrap catalog.
Constructors with literal endpoints can fold to a canonical value.
The planner rewrites a simple containment filter on a text column into
bytewise comparisons. The ordinary scan evaluates these same comparisons
and EXPLAIN displays them. The PostgreSQL reference also folds a wholly
unbounded constant range to true even when a column contains NULL.

Temporary-table reads use range definitions from the current transaction
snapshot. The definitions are removed from the temporary catalog after
each statement. No public range records are retained by a temporary read.

Aggregate and range DDL share an exact signature lookup against supported
builtins and stored SQL functions. Difference functions must take two
subtype arguments and return double precision. Only float8mi is available
for execution as a range difference function. Other valid functions,
additional custom classes, general planning of nested predicates and
user-defined comparison operators remain outside this slice.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_opclass.py && python3 tests/user_ranges.py && python3 tests/range_plans.py && python3 tests/domain_range_subtype.py && python3 tests/temp_tables.py && python3 tests/aggregate_ddl_errors.py'
TMPDIR=/tmp nix-shell --run 'make lint'
```

The 51 operator class observations matched PostgreSQL 18.7. They include
the eight unchanged statements for the incompatible float subtraction
signature and custom class, temporary read visibility across rollback
and recreation, metadata, open and closed bounds, quoting, NULL and
restart. Existing suites also passed 41 user range comparisons per layout,
70 plan and execution checks plus clock checks, 19 domain subtype checks,
39 temporary table observations and 22 aggregate DDL errors. These
focused comparisons carry no whole regression file credit.
Strict lint passed.

The integrated catalog tests verify the fifth projected field rngsubopc,
its OID type and the six built-in operator class OIDs from the pinned
postgres.bki. `RUST_MIN_STACK=8388608 cargo test --bin squeal catalog`
passed all 48 selected tests.
