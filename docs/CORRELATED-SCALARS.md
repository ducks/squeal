# Correlated scalar projections

A scalar subquery in a SELECT list may refer to qualified columns from
its immediate outer query in WHERE. Inner names shadow outer names.
Unqualified columns resolve locally. Repeated references share a single
probe. The predicate sees the inner columns followed by the bound outer
values. Only rows passing the predicate evaluate the result expression.

Zero matches produce a typed NULL. A single match returns its value.
The second match raises SQLSTATE 21000 even if both values are NULL.
The execution checks the statement deadline on each candidate and allows
one million comparisons per SELECT execution across its correlated scalar
projections. Each predicate has at most 32 distinct outer references.

This slice covers direct SELECT list expressions, up to two ordinary table
sources separated by a comma, and predicates including comparisons,
boolean operators, casts and null tests. It excludes correlated targets,
explicit inner joins, grouping, sorting, DISTINCT, pagination, set
operations, further subqueries and volatile expressions. The existing
single-key JSON aggregate path remains separate.

## Verification against PostgreSQL 18.7

~~~sh
make lint test
cargo build --bin squeal
python3 tests/correlated_scalars.py
python3 tests/in_subqueries.py
python3 tests/correlated_arrays.py
python3 tests/signed_in_tags.py
python3 tests/column_catalogs.py
~~~

The scalar test matched 53 observations including field metadata, rows,
cardinality errors, repeated binds, binary results and inferred parameters
inside and outside the subquery. The catalog example uses both predicates
from psql column discovery and both pg_get_expr overloads, including generated columns.
The remaining suites matched 58 IN and EXISTS observations, 39 ARRAY
observations, 48 signed-in tag observations and 34 column observations
per storage layout. No unchanged regression credit is claimed.
