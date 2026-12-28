# Publication metadata

The three PostgreSQL 18.7 publication catalogs expose their typed columns,
relation identities and OID indexes. They have no rows because Squeal has no
publication DDL or replication engine. The publishability check uses the live
relation snapshot. Unknown identities return NULL. System relations, indexes,
views and temporary tables return false. Ordinary permanent tables return true.
Inheritance queries see NULL partition bounds for ordinary inheritance.

Scalar projections and direct CASE results can use a correlated generate_series
over one level of outer columns. Bind the series arguments and WHERE references
as extra typed parameters. Each outer row runs its own query through the usual
scan and aggregate executor. The limit is 32 captures and 10,000 invocations
per statement, with existing series and result size limits. This does not
provide general LATERAL sources. Vector casts preserve the zero-based lower
bound for array_upper and subscripting.

Run `make lint test`, `cargo build --bin squeal` and
`python3 tests/publication_catalogs.py`. Compare the psql publication and
inheritance queries with PostgreSQL, then test the correlated string aggregate
with populated column lists and a NULL list.

A scratch build with the policy catalog changes from 17b34d7 and the SQL CAST
parser from the integer work passed the unchanged PostgreSQL 18.7 bit.sql
through pg_regress, including the psql description of bit_defaults.
