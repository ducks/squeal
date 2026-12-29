# Temporal range plans

Slice 416 simplifies source-free containment projections against constant
date and timestamp-with-time-zone ranges. The executor and verbose EXPLAIN
use the same bound expressions. Literal constructors use range canonicalization
before the planner reads their endpoints. Explicit date infinities remain
values, distinct from missing endpoints.

The planner can eliminate an empty or unbounded test on a known non-null
clock or date. One endpoint requires one comparison. With two endpoints,
stable transaction time can be compared twice. Volatile `clock_timestamp()`
keeps the original containment operation and reads the wall clock once.
The comparison rewrite excludes nullable inputs, arbitrary expressions and
user-defined operator classes.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'make lint && cargo build --bin squeal && python3 tests/range_plans.py && python3 tests/range_operators.py'
```

The PostgreSQL 18.7 comparison covers the thirteen verbose plans from
`rangetypes.sql` lines 650–697 plus their executable queries in both
Postgres/Los Angeles and ISO/UTC sessions. All 70 statements matched,
including additional endpoints, reversed operands, dynamic constructors
and NULL inputs. A separate transaction check observes a changing wall
clock and stable `now()`. All 423 existing range operator probes and strict
lint passed.

Verbose output is limited to supported SELECT expressions on a single
Result node with costs disabled. Table scans, joins, custom operator classes
and the whole upstream file are outside this qualification.
