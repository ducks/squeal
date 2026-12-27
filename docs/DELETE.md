# Single-table DELETE

```sql
DELETE FROM public.posts WHERE id = 42 RETURNING id, title;
```

The optional WHERE predicate selects rows for removal. NULL and false
leave the row in place. Omitting WHERE selects every row. RETURNING reads
unqualified columns from the deleted rows, including repeated columns.
The command tag reports the number removed. Predicates support uncorrelated membership
subqueries, including ORDER BY and OFFSET for session cleanup. Target aliases,
USING and RETURNING expressions remain unsupported.

## Incoming integer references

The engine compares surviving child references with the proposed parent
keys before publishing the replacement table. It checks references by
parent relation OID. A self-reference uses the proposed rows on both
sides, so one statement can remove an entire cycle. NULL child keys
require no match.

Removing a referenced parent key by DELETE or UPDATE fails with SQLSTATE
23503 under NO ACTION. The error includes the constraint name, key and
referencing table. ON DELETE CASCADE and SET NULL are stored, but a
DELETE that would need either action fails with 0A000. Deleting an
unreferenced key remains possible. ON DELETE actions never apply to
parent updates.

## Validation

Run `python3 tests/delete_rows.py` in the Nix shell after building the
debug server and pinned PostgreSQL 18.7 reference tools. Squeal matched
62 observations on each WAL layout including prepared execution, rollback,
self-references, key reuse and parent-key error details. The native test
restarts Squeal with both WAL layouts, compares these observations and
checks unsupported actions separately.
