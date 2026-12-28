# Policy and extended statistics details

The PostgreSQL 18.7 psql client queries pg_policy and pg_statistic_ext
even for ordinary tables without policies or statistics objects. These
catalogs expose the PostgreSQL column types and OID indexes. Both are
empty since policy and extended statistics DDL is unsupported. A lookup
of a missing statistics object returns NULL. This adds no row security
enforcement. The pg_roles view exposes the bootstrap owner and the
roles created in Squeal. It excludes PostgreSQL's predefined groups.

The regnamespace type supports text and binary protocol values, casts
between names and OIDs, and rendering against the schema snapshot.
The two and three argument array_to_string functions skip NULL elements
or substitute the supplied text, using a 1 MiB result limit.

For a one-table ARRAY subquery projecting one column, the predicate
`key = ANY (outer.keys)` accepts a qualified outer array column with a
matching element type. The execution caches the ordered inner keys and
values per statement and tests membership once per pair. Duplicate
inner rows survive, repeated outer keys do not multiply rows, and
NULL or empty arrays match no keys. The existing row and memory
budgets apply, along with a million comparisons per execution.
Expressions as keys or outputs, grouping, LIMIT and set operations
are unsupported in this form.

After `cargo build --bin squeal`, run `python3 tests/psql_policies.py`
in nix-shell. PostgreSQL matched 42 observations in each WAL layout.
Running psql with `-X -E -c "CREATE TABLE t(a int default 1)" -c '\d t'`
on this branch reaches the subsequent publication query. Completing
table descriptions also needs publication and inheritance metadata.
