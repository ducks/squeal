# First wire-session slice

Primary references are the pinned PostgreSQL 18.7 sources:
`src/backend/tcop/backend_startup.c`, `src/interfaces/libpq/fe-connect.c`,
`src/interfaces/libpq/fe-protocol3.c`, and `src/include/libpq/pqcomm.h`.

Start with a loopback-only Tokio listener, bounded startup/query frames, a fixed
connection limit and per-frame deadlines. Trust authentication is for local
development only. A disconnected or malformed client must not terminate the
listener or affect another session.

PostgreSQL 18 libpq still defaults to protocol 3.0 unless its connection options
request a newer version. Test both that default and explicit
`max_protocol_version=3.2`. Initially negotiate 3.2 down to 3.0 using the upstream
NegotiateProtocolVersion message. Its first int32 is the complete protocol
version (196608 for 3.0), followed by the unsupported-option count and option
names. Do not advertise support for 3.2 before implementing its changes.

Use actual parsing and typed execution for SELECT integer literals. Return a
RowDescription with the correct integer type OID, a text DataRow, CommandComplete
and ReadyForQuery. Unsupported statements must return an explicit SQLSTATE and
leave a simple-query session usable. No canned responses keyed to test fixtures.

Validate real psql plus raw TCP cases: split/coalesced messages, length bounds,
early EOF, SSL/GSS rejection, unsupported startup parameters, version negotiation,
error recovery and independent sessions. This is not a complete SQL engine or
an upstream-regression milestone. The full unchanged boolean test belongs to
slice 002.
