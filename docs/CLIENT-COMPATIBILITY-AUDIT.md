# Client compatibility audit for read-only Discourse

Audited 2026-11-29 at Squeal revision
`72d938e7484a4539a91bab5fc6bdab1df1d7c86c`. This is a source audit, not evidence
that Ruby pg or ActiveRecord currently works. No application, database, or
container was started, and no dependencies were installed during this audit.

## Current boundary

`src/server/protocol.rs` accepts PostgreSQL protocol 3.0, negotiates newer minor
versions down, and supports only Query and Terminate after startup. Every other
frontend message receives fatal 0A000 and closes the connection. Thus an extended
query is not merely missing parameter syntax: the entire lifecycle is absent.

Startup uses development trust authentication and supports UTF8, application_name,
known databases and a narrow set of timezone/date-style settings. SSL/GSS receive
N. CancelRequest closes its separate connection without cancelling any query.
The advertised 18.7 version is a compatibility target, not a feature claim.

The listener is loopback-only, with 64 connections. Startup packets are limited
to 10,000 bytes, ordinary frames to 1 MiB, frame reads/writes and database lock
waits to 30 seconds. These are not query cancellation or execution deadlines.
Query results use text encoding for bool/int4/int8/text, NULL lengths, typed
RowDescription, CommandComplete and ReadyForQuery. Errors include SQLSTATE,
message and supported position/detail/hint fields.

`sql::Session` exposes I/T/E transaction status, real serialized transactions,
failed-transaction behavior and disconnect rollback. Its current query method
parses, binds and executes a SQL string as one operation. Outside explicit BEGIN,
each write clones and publishes its own catalog, syncing durable state before
acknowledgement. There is no externally callable nonexecuting prepare/describe
operation, parameter AST, statement registry or portal registry.

`tests/wire_server.py` covers real pinned psql and raw TCP framing, startup,
negotiation, text result metadata, simple-query recovery and session isolation.
It does not exercise Ruby pg, extended messages, binary values or ActiveRecord.

## Why a protocol wrapper would be incorrect

Pinned PostgreSQL 18.7 sources consulted:

- `doc/src/sgml/protocol.sgml`, Extended Query section.
- `src/interfaces/libpq/fe-exec.c`, PQsendQueryParams, PQsendPrepare,
  PQsendQueryPrepared and PQsendQueryGuts.
- `src/backend/tcop/postgres.c`, exec_parse_message, exec_bind_message,
  exec_execute_message, exec_describe_statement_message and ignore_till_sync.

libpq's parameterized execution sends Parse (when needed), Bind, Describe portal,
Execute, then Sync outside pipeline mode. The path remains extended protocol even
when parameter count is zero. A named preparation uses Parse, and later execution
reuses the statement rather than resending its SQL.

Parse must validate without executing writes. Describe must produce metadata
without running a query or manufacturing parameter values. Bind associates
actual values and format codes with a portal. Execute sends rows and completion,
but does not itself send RowDescription or ReadyForQuery. Sync emits ReadyForQuery
and commits or rolls back the implicit extended cycle, while preserving explicit
BEGIN transaction blocks. An extended error discards subsequent messages until
Sync. Reusing the current auto-publishing Session::query for each Execute would
incorrectly preserve earlier writes when a later error should abort that cycle.

Prepared statements and portals have different lifetimes: named statements last
for the session unless closed; portals end with their transaction. Unnamed Parse
and Bind replace their unnamed object, and a simple Query destroys unnamed state.
Nonzero Execute row counts suspend a portal rather than silently truncating it.
Close and Flush also have defined behavior. Explicitly bounded or unsupported
features must fail honestly without corrupting synchronization or committing work.

## Recommended sequence

1. Add a real Ruby pg baseline test with disposable, isolated reference and Squeal
   processes. Use the actual driver's simple-query API to compare typed metadata,
   NULLs, UTF8, SQLSTATEs, transaction status, rollback and recovery. Include an
   explicit characterization of today's extended-query rejection. This is the
   smallest honest first gate; it establishes client tooling, not Rails readiness.
2. Add typed parameter expressions and a nonexecuting prepare/describe interface.
   Preserve `$n` as parameters, never SQL string interpolation. Cover explicit
   OIDs, inference in the supported type subset, NULLs, missing/extra parameters,
   conflicting uses and errors before any write. Determine statement result shape
   from binding, including empty result sets and DDL command metadata.
3. Implement a bounded extended-query state machine and implicit-cycle transaction
   ownership. Start with a declared set of formats and SQL types. Test Parse,
   Bind, Describe, Execute, Sync, Close, Flush, skip-until-Sync and disconnect with
   real pg exec_params plus adversarial frames. Do not call this full pg support
   before named preparation, lifecycle and supported binary formats are covered.
4. Exercise named preparation/rebinding and portal suspension, with explicit caps
   on retained SQL bytes, parameter counts/value bytes, statements, portals and
   buffered result payload. Validate malformed lengths and format cardinalities
   before allocation. Test errors at every phase both inside and outside BEGIN.
5. Boot the actual ActiveRecord adapter against the pinned reference and record
   its setup, catalogs, type-map and parameter traffic. Implement those semantics
   from the captured workload before claiming the adapter gate. This is distinct
   from a complete Discourse boot and anonymous page-request trace.

No initial gate removes the need for actual Discourse behavior later. Visitor
read-only mode does not prove that boot, job processing or requests issue no
writes. Do not silently acknowledge SET, spoof catalog rows or disable prepared
execution merely to get a page to render.

## Local tooling observations

The parallel [workload audit](DISCOURSE-WORKLOAD-AUDIT.md) subsequently verified
an installed host toolchain via `~/discourse/bin/discourse-env`: Ruby 4.0.9,
pg 1.7.0, ActiveRecord 8.1.4.1 and libpq 18.6. It is suitable for the isolated
baseline probe; the PATH and vendor-directory observations below do not mean
that no usable Ruby environment exists. Its versions must be recorded, since
this local wrapper is not itself a reproducible dependency pin.

The inspected Discourse Gemfile.lock lists Ruby 4.0.7, pg 1.7.0 platform packages,
ActiveRecord 8.1.4.1 and Bundler 4.0.23. These are lockfile observations, not a
verified installed runtime. Neither ruby nor bundle is on this shell's PATH.
The existing Squeal shell.nix provides neither Ruby nor pg.

Discourse's vendor/bundle is a symlink to `/var/www/discourse/vendor/bundle`, which
is absent in this host environment. A search of the local Ruby 3.2 gem directory
found no pg gemspec or pg_ext.so. Do not treat that old gem directory as an
environment matching the current app lockfile.

`~/discourse/nix-shells/discourse-app.nix` already selects Ruby 4 from a
checksum-pinned nixpkgs-unstable tarball and includes Bundler and PostgreSQL tools.
Its shell hook sets application-specific database variables and service helpers,
so inspect/isolate those before reusing it for Squeal tests. Prefer a dedicated
client-test environment with pinned Ruby/pg and recorded PG.library_version.
The client libpq version can differ from the pinned reference server; record both
instead of attributing the driver's behavior to the server version.

Client tests should clear ambient PG variables, use explicit loopback endpoints
and disposable databases, and retain versions and results without credentials.
Raw TCP tests remain necessary for malformed frames and lifecycle sequences the
normal driver never produces. Neither client baseline nor protocol tests should
increment the unchanged upstream 235-file regression score.
