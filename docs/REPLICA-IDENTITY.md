# Replica identity selection

ALTER TABLE accepts REPLICA IDENTITY DEFAULT, FULL, NOTHING and USING INDEX.
The selected key must be unique, immediate and have non-null key columns.
Expression and partial indexes are ineligible. Non-key INCLUDE columns do
not have to be non-null. Dropping a selected index leaves index mode without
a usable key. Recreating its name does not select a replacement.

The table definition carries the policy through restart and widening
integer column rewrites. pg_class.relreplident and pg_index.indisreplident
report the same decision. DROP NOT NULL checks the selected key before
changing the constraint. Logical replication transport is outside scope.

Run `python3 tests/replica_identity.py` after building the native server.

PostgreSQL 18.7 and Squeal agreed on 42 observations across restart,
rollback, missing, nullable and non-unique indexes, selection changes,
widening a constrained key and reusing a dropped index name.
