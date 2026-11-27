# Implementation status

Updated 2026-11-27. Active slice: 002 on `feat/first-upstream-pass`.

- Target: PostgreSQL 18.7, official source archive and regression fixtures verified.
- Reference PostgreSQL: **235/235 unchanged upstream tests passed**.
- Squeal: **1/235 unchanged upstream tests passed**, the complete boolean file.
- In-memory tables, inserts, cross joins, filtering, ordering, typed scalar values,
  boolean casts and three-valued logic work. All table data is volatile.
- Explicit transactions, durable storage and extended protocol remain unsupported.

The initial Squeal pass is retained under
`evidence/runs/1795799913989224105-3514865-squeal/`. A clean-revision confirmation
will be recorded before closing slice 002. The reference baseline is under
`evidence/runs/1795745627637598652-1747041-reference/`.
Raw runs and built tools remain local ignored artifacts.

## Validation

```sh
nix-shell --run 'make test && make lint && make test-wire && make test-sql'
nix-shell --run 'make test-upstream'
```

Seven Rust tests, six bootstrap tests and eleven wire integration tests pass.
Twenty-nine independent SQL statements match real PostgreSQL's exit status,
stdout and stderr exactly. Checks cover the full boolean truth table, runtime
short-circuiting, NULL input validation, aliases, different table names and values,
quoted identifiers, cross joins, sorting, cross-session visibility and failed
multi-row inserts leaving the table unchanged. Formatting and Clippy pass.

The complete unchanged upstream boolean file passed through unmodified pg_regress
and psql. Squeal starts empty postgres and regression catalogs and the driver uses
--use-existing. No fixture tables or query results are injected. Boolean was
independently audited as not requiring test_setup, external data or C helpers.

Reports include the server executable hash, engine revision, source pin, selected
and full-suite counts, explicit database provisioning and volatile storage mode.
Session settings reflect pg_regress's own overrides, including Los Angeles time,
Postgres/MDY dates and postgres_verbose intervals.

## Earlier milestones

Runner merged as `6d910f9`; wire-session server merged as `bfa0d87`.
The runner's twelve fault cases cover startup failure, missing executables,
wrong versions, modified fixtures, output mismatches, refused connections,
timeouts, crashes and SIGTERM. The original 235-test reference baseline passed.
The wire suite checks psql, protocol negotiation, malformed frames, connection
limits, independent sessions and SQL error recovery.

## Limits

See [SQL subset](SQL-SUBSET.md), [wire scope](WIRE-PROTOCOL.md) and
[dependency audit](DEPENDENCIES.md). The other 234 tests remain unattempted against
Squeal. Conservative prerequisites preserve earlier schedule stages; minimal
standalone prerequisites for those tests are not claimed. PostgreSQL C-module
compatibility is unsupported.

Every scored run compares regression fixtures directly with the checksum-pinned
archive. Compiled tool hashes are recorded, but this does not establish every
instruction's build provenance. Nixpkgs is not pinned. The upstream-pass score
says nothing about crash recovery, production safety or general SQL compatibility.
