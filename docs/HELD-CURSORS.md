# Held SQL cursors

DECLARE CURSOR WITH HOLD materializes its query into the existing bounded
cursor store. Committed snapshots retain row data and position for the
session, and lose their positioned-update headers. A rollback keeps cursor
movements on prior committed snapshots and discards new declarations. CLOSE
and CLOSE ALL release retained data. The pg_cursors view exposes holdability.

The store still limits all entries together to 64 cursors and 32 MiB.
Cursor execution is eager. Spill files and incremental query execution are
outside this implementation.

Run python3 tests/held_cursors.py after building squeal to compare the
session lifecycle with PostgreSQL.
