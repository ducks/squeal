# Derived tables

Slice 011b133 adds uncorrelated SELECT sources. For example, the group
membership lookup in Discourse uses

```sql
SELECT "groups"."id" FROM (SELECT 0 AS id) AS groups;
```

The inner query binds in a separate relation scope. A table alias exposes
only the projected columns and their types. The alias is optional, in which
case unqualified columns and `*` are available. Joins, nested sources,
ordinary views, grouping, ordering, pagination and UNION use their normal
query plans. A single derived input can stop when the caller stops. A join
can buffer its input within the existing 10,000 row and 32 MiB query
budgets. A LIMIT on the outer query does not promise early termination
inside a join.

The parser allows six nested SELECT levels and up to sixteen subqueries per
statement. A column alias list after a table alias renames the leading
columns of a table, parenthesized TABLE source, SELECT or VALUES. Extra
aliases raise 42P10 after star expansion. VALUES accepts homogeneous
literal columns with casts and unary signs. LATERAL, references to
sibling inputs and stored views containing derived tables remain unsupported.
Extended queries share a parameter scope across SELECT boundaries. Bound
snapshots retain and charge physical input tables once even when a view,
a derived source and a UNION arm reference the same table.

## Verification

Run in the project Nix shell with Rust 1.86 and PostgreSQL 18.7.

```sh
cargo build --bin squeal
python3 tests/derived_tables.py
python3 tests/grouped_joins.py
make lint test
```

The derived table probe compared 42 observations against PostgreSQL,
including four extended conversations. It checks five native bounds and
unsupported forms separately. The grouped join probe matched 19 comparisons
plus six SQLSTATE checks. A snapshot test verifies deduplication and checks
that dropping a source view and its underlying table does not change a bound
snapshot.
