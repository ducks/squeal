# Database-wide ANALYZE and temporary tables

Spec 129 adds SET ROLE, SHOW role and RESET ROLE for maintenance by the
bootstrap user. The command uses a catalog role identity. A switched role
can work with its own temporary tables and run ANALYZE. Other owners'
tables are skipped. This is a limited command set with no general ACL or
membership model. Switched roles do not support COPY, extended query
execution of data statements or permanent data changes.

Temporary tables support empty column lists, inheritance within the session,
index creation, and ON COMMIT DELETE ROWS. Commit clears the rows and
rebuilds the indexes before publishing any durable changes. Savepoints
preserve the staged temporary catalog. The database reserves identities
while all temporary definitions and data stay local to the session.

Simple queries see temporary names through regclass and pg_class.
The temporary parent's relhassubclass flag can remain true after its last
child is dropped until maintenance refreshes the flag. Persistent parents
report current children directly. Catalog visibility outside pg_class,
cross-session role dependencies and full PostgreSQL warning output remain
incomplete.

## Verification

Run `cargo build --bin squeal && python3 tests/maintain_every.py && python3 tests/temp_tables.py`
against the pinned PostgreSQL 18.7 reference. The first differential covers
role rollback, owner filtering, temporary inheritance, empty tables and
indexed commit cleanup. The second checks isolation and verifies both
WAL layouts exclude private table contents and names.

The upstream maintain_every file also requires support for an index on a
constant integer expression. A combined probe with the separate index
change passed. Without that change the only difference was the expression
index creation error. To run the unmodified
test, set REF to the pinned PostgreSQL build and PORT to the port of a
fresh Squeal database named regression.

```sh
TESTS="$REF/postgresql-18.7/src/test/regress"
REGRESS="$REF/build/src/test/regress"
OUT="$(mktemp -d)"
LC_ALL=C TZ=UTC "$REGRESS/pg_regress" --bindir="$REF/install/bin" \
  --inputdir="$TESTS" --expecteddir="$TESTS" --outputdir="$OUT" \
  --dlpath="$REGRESS" --host=127.0.0.1 --port="$PORT" \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing maintain_every
```
