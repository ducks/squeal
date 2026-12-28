# Constraint catalog

Spec 120 exposes pg_constraint (2606) and its OID index (2667). The first
22 fields through confkey come from the supported user-table constraints.
The catalog includes NOT NULL, named CHECK, primary keys and foreign keys.
The column numbers in conkey and confkey are one-based smallint arrays.
An independent unique index does not create a constraint row.

Squeal reserves constraint identities in the same transaction allocation
step as the corresponding table or index. A rollback discards the change
and keeps the reservation. Opening a legacy durable catalog assigns its
first constraint identities after NOT NULL names have been migrated.
New inherited NOT NULL constraints retain the first parent's constraint
name unless locally redeclared. Legacy catalogs lack the original locality
information, so their existing names are treated as local.

Both pg_get_constraintdef forms use definitions captured with the query
snapshot. Unknown OIDs return NULL. CHECK rendering uses the existing
expression renderer and raises 0A000 when the expression is outside its
subset. Formatting of complex expressions and search-path qualification
of foreign key targets remain incomplete. Operator arrays and conbin are
unavailable. The catalog covers user constraints and omits system bootstrap
constraints, domains, partition constraints, exclusions and SQL UNIQUE
constraints.

## Verification

Run `cargo build --bin squeal && python3 tests/constraint_catalog.py`
with the pinned PostgreSQL 18.7 reference available. The differential
checks 24 statements including the psql attribute join, key order, deferred
status, inherited constraints and both definition forms. It compares OIDs
within each database, repeats reads after native restart and checks
rollback and drop/recreate behavior.

The unchanged standalone create_table_like probe on this branch reaches
the first identity table description, where the incoming foreign key query
needs UNION ALL VALUES. This slice alone does not pass that file.
