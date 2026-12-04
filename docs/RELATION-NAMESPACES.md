# Relation qualification

Slice 011b7 adds structured relation names for the existing `public` user schema
and implemented `pg_catalog` relations. A schema and a relation identifier are
separate fields throughout parsing, binding, prepared writes and snapshots.

`public.items` and `items` resolve to the same public table. `"public.items"`
is a different identifier, equivalent to `public."public.items"`. Quoted case
is preserved. Table aliases and base-name column qualifiers work normally:
`SELECT items.id FROM public.items` and `SELECT i.id FROM public.items AS i`.

Explicit qualification never falls back to another schema. `pg_catalog.items`
cannot read a public table named items; `public.pg_type` cannot read the built-in
catalog. Unqualified built-in catalog names retain their existing precedence.
Public catalog shadowing remains explicitly unsupported, as before this slice.

Snapshots resolve every source before deduplicating by public identity, charge
one copy for qualified/unqualified references to the same table, and preserve
their existing isolation. Active portals block dropping the table regardless of
which spelling the DROP uses. Storage continues to encode public table names
as single identifiers, so existing WAL/checkpoints require no format migration.

## Boundaries

This is a bounded qualification slice, not custom schema support. CREATE SCHEMA,
custom search paths, temporary schemas, schema privileges, catalog writes and
catalog shadowing remain unsupported. Existing settings accept only public or
the default search path. Three-part database qualification, qualified functions,
qualified types and three-part column references remain unsupported. Use table
aliases or base-name column qualifiers for supported qualified relations.

Missing relations fail with 42P01. Creating in a missing schema fails with
3F000. Attempts to write pg_catalog or shadow supported catalogs fail explicitly
with 0A000. Error message/position and unsupported-syntax phase parity are not
claimed by successful-query comparisons.

## Validation

```sh
nix-shell --run 'make test lint test-sql test-named-wire test-extended-wire test-wire test-transactions test-storage'
```

The independent reference tests cover qualified/unqualified DDL and DML,
quoted dots and case, catalog lookup, joins, prepared INSERT/SELECT, rollback
and commit. Engine tests separately exercise schema isolation, explicit scope
errors, deduplicated snapshot accounting and mutation after capture. Real
process recovery checks both checkpoint and WAL paths while retaining two
distinct tables named `named` and `public.named`.

Qualification passed 111 Rust tests, 15 Python tests, 1,058 SQL comparisons,
six new exact protocol conversations and two persistent SQL scripts. Named
portals (18), extended wire (23), simple wire (14), transactions (7), and storage
(28) pass. The real ActiveRecord probe also matches with qualified CREATE,
prepared SELECT and DROP. Evidence is recorded in
[011b7-relation-namespaces.json](../evidence/milestones/011b7-relation-namespaces.json).
The whole upstream suite was not rerun; the score remains 2/235.
Discourse import and boot remain unqualified.
