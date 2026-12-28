# Positioned updates

A direct cursor over a single permanent heap that projects CTID retains
both its relation identity and each result row's address. UPDATE WHERE
CURRENT OF uses that address at the current cursor position. The update
seeks the live heap directory before matching the row and applies the
same assignment, constraint, index maintenance and staged publication
as ordinary UPDATE. The write path still copies the full staged table.

EXPLAIN ANALYZE with costs, timing, buffers and summary disabled executes
that update and reports the scanned and returned row counts. A cursor
outside its result rows fails with SQLSTATE 24000. An unknown cursor
fails with 34000. Positioned updates currently require a single
unaliased target, simple protocol and an explicitly projected CTID.
They cannot target an UPDATE FROM join or a temporary table.

tests/positioned_update.py compares cursor positions, RETURNING,
analyzed writes, rollback and errors with PostgreSQL.
