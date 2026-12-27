# Inserting rows from a query

Discourse inserts group read positions from a join of topic permissions
and group memberships. Simple queries can now use a SELECT source, including
joins, filters and ordering, with INSERT and column RETURNING lists.

The engine validates assignment types even for an empty selection. It
materializes the source under row and byte limits before changing the
target. Self reads see the original rows. The normal INSERT path applies
defaults, constraints, triggers and indexes. ON CONFLICT accepts at most
one source row. Larger conflict batches and extended protocol source
queries fail explicitly. Unknown string literals in a direct projection
without stars or unions can take the destination type.

Run `make test-login-queries lint test`. The 80 PostgreSQL comparisons
include 16 new checks for joined input, empty selections, mismatched
columns, conflicts, atomic duplicate rejection and self reads.

## Proposed rows in conflict updates

A single-row conflict update can read the incoming row as EXCLUDED and
the existing row by table name. The proposed values include defaults
and conversions. Both sources are available in SET and WHERE. RETURNING
reads the resulting target row.

```sql
INSERT INTO documents (id, body, terms) VALUES (1, 'garden', 'basil:1A')
ON CONFLICT (id) DO UPDATE SET body = excluded.body, terms = excluded.terms
RETURNING id, body, terms;
```

Run `make test-login-queries test-row-mutations lint test`. All 100 login
observations matched PostgreSQL 18.7, including 14 checks for search row
upserts, ambiguous and missing columns, constraints and rollback. In a
disposable clone, ActiveRecord updated an existing UserSearchData row
and inserted a new PostSearchData row with tsvector values.
