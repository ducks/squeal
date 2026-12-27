# First wire-session slice

Primary references are the pinned PostgreSQL 18.7 sources:
`src/backend/tcop/backend_startup.c`, `src/interfaces/libpq/fe-connect.c`,
`src/interfaces/libpq/fe-protocol3.c`, and `src/include/libpq/pqcomm.h`.

The server has a loopback-only Tokio listener with two runtime workers, 10,000-byte
startup packets, 4 MiB simple query frames, 1 MiB extended and COPY frames,
64 connections and 30-second frame deadlines.
Trust authentication is for local
development only. A disconnected or malformed client must not terminate the
listener or affect another session.

PostgreSQL 18 libpq still defaults to protocol 3.0 unless its connection options
request a newer version. Test both that default and explicit
`max_protocol_version=3.2`. Initially negotiate 3.2 down to 3.0 using the upstream
NegotiateProtocolVersion message. Its first int32 is the complete protocol
version (196608 for 3.0), followed by the unsupported-option count and option
names. Do not advertise support for 3.2 before implementing its changes.

The implemented parser and binder produce a constant plan for SELECT integer
literals. The executor returns int4 or int8 values. Responses include a
RowDescription with the correct integer type OID, a text DataRow, CommandComplete
and ReadyForQuery. Unsupported statements return an explicit SQLSTATE and
leave a simple-query session usable. No responses are keyed to test fixtures.

The default database is `postgres`; --database creates additional separate
catalogs (persisted when --data-dir is supplied). Startup accepts user, application_name and UTF8
encoding. Unsupported startup settings fail explicitly. SSL and GSS requests
receive N; this service is plaintext. Bounded [extended queries](EXTENDED-PROTOCOL.md)
and [named preparation](NAMED-STATEMENTS.md) are implemented; suspension, cancellation,
and extended isolation modes are not yet implemented. Explicit
transactions report ReadyForQuery I/T/E and roll back on disconnect. The initial SQL subset
and storage modes are documented in SQL-SUBSET.md.
The advertised server version is the compatibility target, not a
claim that Squeal implements PostgreSQL 18.7's full feature set.

Validate real psql plus raw TCP cases: split/coalesced messages, length bounds,
early EOF, SSL/GSS rejection, unsupported startup parameters, version negotiation,
error recovery and independent sessions. This is not a complete SQL engine or
an upstream-regression milestone. The full unchanged boolean test belongs to
slice 002.

## Simple query frame boundary

Slice 011b143 increased the Q message limit after a development stylesheet
cache INSERT sent a 3,740,856-byte frame. The length includes the four-byte
length word and trailing NUL, excluding the tag. A larger Q message increases
peak parsing memory, especially for concurrent requests. The catalog budget,
COPY and extended protocol limits are unchanged.

Run `make test-wire` in the Nix shell. All 15 tests passed, including an
exactly 4 MiB INSERT followed by a length check on the same connection.
The invalid-frame test rejects a Q length one byte above 4 MiB and Parse,
Bind and CopyData lengths one byte above 1 MiB.
