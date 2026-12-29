# Replica key constraints

The constraint catalog distinguishes deferrable but initially immediate
keys from keys deferred until commit. UPDATE checks the former against
the resulting table, allowing swaps within one statement. Both are
ineligible as replica identity. SET CONSTRAINTS remains unsupported.

Named NOT NULL constraints added NOT VALID on ordinary tables allow old
nulls and reject new violations. VALIDATE CONSTRAINT scans existing rows
before changing the catalog. An unvalidated constraint cannot establish
replica key eligibility.

Single-value integer list partitions can attach compatible standalone
tables to unindexed parents. ALTER TABLE ONLY can build the primary
index separately on parent and child. The existing index partition
catalog reports validity as attachments complete.

Unique indexes also accept literal int4 keys. The literal contributes
its own non-null value to each indexed tuple, including rows whose
other columns are null. Expression keys remain ineligible.

Verbose catalog inspection supports pg_get_partkeydef for list and
range keys, deparsed bounds, text comparisons in partial index
definitions and a bounded ARRAY projection prefixing unnested text
elements. General set-returning functions in FROM are outside scope.

## Evidence

Unchanged PostgreSQL 18.7 pg_regress replica_identity passed on a fresh
native database without test_setup. It creates its own ordinary and
partitioned tables, indexes, sequences and constraints. It relies on
built-in catalogs and psql description queries and drops the test tables
on completion. No earlier scheduled script is required.

The paired tests matched 32 observations in tests/replica_constraints.py,
20 in tests/not_valid_not_null.py, 42 in tests/replica_identity.py and
53 in tests/partition_tree.py. These include restart, rollback, failed
partition attachment, validation, statement-level uniqueness, nullable
index keys, array projections and partition descriptions.

Additional paired checks passed in tests/covering_constraints.py (33),
tests/constraint_catalog.py (25), tests/index_attribute.py (23) and
tests/unique_indexes.py (183).
