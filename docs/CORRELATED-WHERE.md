# Scalar subqueries in filters (486)

Scalar subqueries inside outer WHERE expressions can now reference an outer
column through their own WHERE clause. The planner resolves local names
first and binds outer references as typed parameters. Each outer row uses
the existing bounded scalar executor. Empty results yield NULL and a second
result raises SQLSTATE 21000.

```sh
cargo build --bin squeal
python3 tests/correlated_where.py
python3 tests/correlated_scalars.py
python3 tests/correlated_arrays.py
make lint
```

All 16 filter observations matched PostgreSQL 18.7, including a pg_type
filter that probes pg_class, joined columns, NULL results, shadowed aliases
and a cardinality error. The existing scalar and array suites passed 53 and
39 comparisons. Nested memberships, UNION arms and correlations outside
the supported inner predicates remain limited. The executor retains its
10,000 dependent scan limit.
