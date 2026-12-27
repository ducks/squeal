# EXISTS predicates

EXISTS returns a boolean indicating whether the inner SELECT produces
at least one row. A NULL target still counts as a row. PostgreSQL checks
the inner target names even though the executor can skip computing
their values.

~~~sql
SELECT p.id FROM parents p
WHERE NOT EXISTS (
    SELECT 1 FROM children c
    WHERE c.parent_id = p.id AND c.region = p.region AND c.enabled
);
~~~

For uncorrelated queries the executor stops at the first qualifying
row. For correlated queries it keeps a set of distinct tuples from
the inner expressions and checks the outer columns against that set.
A NULL in any equality key prevents a match. The set is built only when
the predicate is reached and is scoped to one execution, including
one execution of a prepared statement.

The supported correlation is a conjunction of equality predicates with
qualified outer columns on either side and inner expressions on the
other. Local filters stay inside the subquery. Up to 32 keys can be
combined. The existing row, subquery and shared memory limits apply.
Correlated grouping, pagination, set operations, volatile predicates
and mutations using EXISTS remain unsupported.

## Verification

In the Nix shell with PostgreSQL 18.7 installed, run

~~~sh
make lint test
cargo build --bin squeal
python3 tests/in_subqueries.py
python3 tests/correlated_arrays.py
~~~

The suites compared 58 membership and existence observations and 39
correlated array observations. The existence tests exercise empty input,
NULLs, duplicates, qualified outer references, mixed integer widths,
array subscripts, local boolean tests and repeated parameter bindings.
The upstream sanity query also depends on catalog columns and vector
subscripting provided separately.
