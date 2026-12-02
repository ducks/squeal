# ActiveRecord next-gate audit

Update after 007i3: the actual adapter also passes typed table reads, eight
executions of one prepared statement, commit/rollback and failed-transaction
recovery without reconnecting. See [operations scope](ADAPTER-OPERATIONS.md) and
[evidence](../evidence/milestones/007i3-activerecord-operations.json).
The bounded 007i gate is complete. Next is 011a reference Discourse capture;
model introspection and application boot remain unqualified.

Update after 007i2i: the unchanged initialization probe now passes, including
SELECT 1 and prepared-statement reuse returning 7 and 9. See
[catalog scope](TYPE-CATALOGS.md) and
[successful probe](../evidence/milestones/007i2i-activerecord.json).
Next is 007i3: typed table reads and transaction commit/rollback/recovery through
the actual adapter. This is not a Discourse boot or model-introspection result.
The earlier blockers below are historical evidence.

Update after 007i2a: IN expressions now parse, and the adapter stops at the
missing pg_type relation (42P01). See [IN expressions](IN-EXPRESSIONS.md) and
[current probe](../evidence/milestones/007i2a-activerecord.json).

Update after 007i1: the first three SET commands now succeed. The current
failure is IN/type catalog discovery. See [session settings](SESSION-SETTINGS.md)
and [new evidence](../evidence/milestones/007i1-activerecord.json).
The original baseline and investigation below are retained for comparison.

The actual installed ActiveRecord adapter now has a measured first blocker:
`SET client_min_messages TO 'warning'` receives Squeal 0A000 during connection
configuration. The application SELECT has not reached normal execution yet.
This is a SQL/session-configuration boundary, not a missing cursor-suspension
requirement.

Evidence: `evidence/runs/activerecord-next-gate.json`, retained as
[baseline evidence](../evidence/milestones/007i-activerecord-baseline.json).
This diagnostic reports `qualified=false` and grants no upstream-file credit.
The report records the
Squeal binary SHA-256 and source HEAD, Ruby 4.0.9, ActiveRecord 8.1.4.1, pg
1.7.0, and client libpq 18.6. PostgreSQL reference server 18.7 completed adapter
initialization, SELECT 1, and two executions of prepared statement `a1` with
different bind values, returning 7 and 9.

```sh
nix-shell --run '/home/ducks/discourse/bin/discourse-env python3 tests/activerecord_probe.py > evidence/runs/activerecord-next-gate.json'
```

The probe uses unmodified ActiveRecord, with SQL notifications as an observer.
It starts a fresh temporary PostgreSQL cluster and an ephemeral in-memory Squeal
process, using explicit loopback endpoints and cleared ambient PG variables.
It does not boot Discourse, start a container, alter an application database,
patch the adapter, replace SQL, or disable preparation. Both processes are
terminated and waited for after the run. The local gem wrapper supplies the
installed runtime; it is observed tooling, not a reproducible dependency pin.

## Measured initialization sequence

For a minimal explicit PostgreSQL connection configuration, without custom
schema_search_path, encoding, or variables, the reference receives:

1. `SET client_min_messages TO 'warning'`
2. `SET standard_conforming_strings = on`
3. `SET intervalstyle = iso_8601`
4. `SELECT t.oid, t.typname FROM pg_type AS t WHERE t.typname IN (...)`
   for built-in numeric, boolean, and timestamp decoder names.
5. `SET SESSION timezone TO 'UTC'`
6. `SHOW search_path`
7. A `pg_type LEFT JOIN pg_range` query selecting `oid`, `typname`, `typelem`,
   `typdelim`, `typinput`, `rngsubtype`, `typtype`, and `typbasetype`, filtered
   by known type names.
8. The same type query filtered by `typtype IN ('r', 'e', 'd')`.
9. The same type query filtered by `typelem IN (...)`, using previously mapped
   OIDs to discover array types.
10. The requested `SELECT 1`, followed by two prepared executions of
    `SELECT $1::int AS n`.

Exact SQL and ordering are in the evidence. The initialization list depends on
configuration and the actual server catalog: the array OID list comes from
previous results, and timezone decoder setup depends on discovered timestamp
types. Do not hardcode this reference cluster's OID list or pretend all listed
types exist in Squeal.

The Squeal report records both the failed SET and an outer SELECT notification.
That outer notification wraps lazy connection setup; it does not mean SELECT 1
was executed and independently failed. The first unsupported server operation
is the SET shown above.

## Does the adapter need positive Execute row limits?

Not for this gate or ordinary prepared-statement reuse. Installed adapter
`postgresql/database_statements.rb`, `perform_query`, calls:

- `async_exec` when there are no binds and preparation is not requested;
- `exec_params` for unprepared parameterized execution;
- `prepare` once through the statement cache, then `exec_prepared` for repeated
  prepared execution.

The measured prepared calls both report statement name `a1`. Pinned libpq
`src/interfaces/libpq/fe-exec.c`, `PQsendQueryGuts`, constructs Execute with
max_rows = 0, followed by Sync outside pipeline mode. Positive row limits and
PortalSuspended are separate protocol capabilities; implementing them is not
a prerequisite to testing real adapter initialization and ordinary model reads.
This conclusion is grounded in adapter/libpq source and successful real client
reuse, not a claim that every Rails extension or streaming library avoids
cursors. The client library version is 18.6; the consulted reference libpq source
is 18.7, as recorded separately from the actual runtime versions.

## Next bounded work

1. Implement genuine session settings and SHOW for the required supported
   settings, with validation, defaults, transaction behavior, and effects where
   applicable. Do not acknowledge an ignored SET just to advance the trace.
2. Provide catalog-backed `pg_type` metadata for types actually supported, plus
   `pg_range` semantics for the supported type inventory. Run the captured
   relational queries through normal parsing/binding, including IN predicates
   and LEFT JOIN, rather than recognizing adapter query strings.
3. Rerun this unchanged client probe. Preserve each newly exposed blocker and
   verify SELECT 1 plus named prepared reuse on the same connection.
4. Only then expand to a real model/table read. That introduces catalog and
   schema inspection beyond this gate, including `pg_attribute`, `pg_attrdef`,
   `pg_collation`, regclass resolution, `format_type`, `pg_get_expr`, and column
   comments/identity/generated metadata. A Discourse boot is a later workload.

The required settings and catalog behavior must be specified against PostgreSQL
before implementation. Passing adapter initialization does not imply support
for every catalog type, migrations, application boot, or Discourse's read-only
page workload. Conversely, unfinished streaming cursors should not obscure the
concrete initialization blockers measured here.

## Local source references

Under `~/discourse/discourse/.gems/gems/activerecord-8.1.4.1/lib/active_record/`:

- `connection_adapters/postgresql_adapter.rb`: `configure_connection`,
  `add_pg_decoders`, `load_types_queries`, `prepare_statement`, and
  `column_definitions`.
- `connection_adapters/postgresql/database_statements.rb`: `perform_query`.
- `connection_adapters/postgresql/oid/type_map_initializer.rb`: metadata-based
  type registration and the three initialization filters.

`docs/CLIENT-COMPATIBILITY-AUDIT.md` is a historical audit at its recorded
revision. Its simple-query-only implementation description is no longer the
current boundary; retain that chronology rather than treating it as a current
capability report.
