# Cursor startup

An OPEN reserves the portal before running its SELECT. Dynamic CLOSE of
that name fails while setup is active. CLOSE ALL skips active portals and
removes other SQL cursors. A successful statement publishes new cursors
and close operations. A failure discards pending opens. Savepoint rollback
keeps the existing cursor movement rules.

The procedural subset handles a named refcursor, one OPEN, optional
single-integer FETCH and NOTICE, and integer functions with conditional
EXECUTE of CLOSE. The condition can use one uncorrelated EXISTS over
pg_cursors. Non-volatile functions cannot open a locking query. Only
the active extended portal and SQL cursors participate in this view.
The view exposes name, holdability, binary format and scrollability.
Planning does not pre-evaluate the stable SQL wrapper. Function execution
occurs when its expression is evaluated during the scan.

The paired coverage lives in tests/portal_startup.py.
