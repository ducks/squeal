# Implementation status

Updated 2026-11-27. Slice 003 is complete on `feat/transactions`.

- Target: PostgreSQL 18.7, official source archive and regression fixtures verified.
- Reference PostgreSQL: **235/235 unchanged upstream tests passed**.
- Squeal: **1/235 unchanged upstream tests passed**, the complete boolean file.
- In-memory tables, inserts, cross joins, filtering, ordering, typed scalar values,
  boolean casts and three-valued logic work. All table data is volatile.
- Explicit transactions support commit, rollback, failed states and transactional DDL
  under a database-wide serialization lock. Durable storage and extended protocol
  remain unsupported.

The clean-revision Squeal pass at `4e0a1e4a645d988fdc619803108af3fe7b8a8b06`
is retained under `evidence/runs/1795800185346522163-3525263-squeal/`.
[Committed milestone evidence](../evidence/milestones/002-boolean.json) records
the original report hash, binary fingerprint and identical SHA-256 hashes for
the upstream expected output and Squeal output. The reference baseline is under
`evidence/runs/1795745627637598652-1747041-reference/`.
Raw runs and built tools remain local ignored artifacts.

The Squeal negative-control run at
`evidence/runs/1795800265446647696-3527350-squeal/` deliberately changed only a
disposable expectation, failed with the expected diff, and recorded zero passes.

## Validation

Transaction slice: `make test-transactions` passes seven real-TCP cases for
rollback, catalog changes, failed transactions, blocking readers, disconnect
cleanup, warnings and unsupported forms. The persistent-session transaction
script in `make test-sql` matches PostgreSQL's exit status, stdout and stderr.
The unchanged boolean test passed again at
`evidence/runs/1795804187825406454-3641400-squeal/`.

The unchanged upstream transactions file was attempted at
`evidence/runs/1795804052701641164-3637076-squeal/` and failed. It is explicitly
classified as a diagnostic with missing prerequisites, not an exact score.
See [transaction semantics and blockers](TRANSACTIONS.md).

```sh
nix-shell --run 'make test && make lint && make test-wire && make test-sql'
nix-shell --run 'make test-transactions'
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

See [SQL subset](SQL-SUBSET.md), [wire scope](WIRE-PROTOCOL.md),
[transaction scope](TRANSACTIONS.md) and
[dependency audit](DEPENDENCIES.md). The other 234 tests remain unattempted against
Squeal in scored runs. The transactions file has only the failed diagnostic
attempt above. Conservative prerequisites preserve earlier schedule stages; minimal
standalone prerequisites for those tests are not claimed. PostgreSQL C-module
compatibility is unsupported.

Every scored run compares regression fixtures directly with the checksum-pinned
archive. Compiled tool hashes are recorded, but this does not establish every
instruction's build provenance. Nixpkgs is not pinned. The upstream-pass score
says nothing about crash recovery, production safety or general SQL compatibility.

The [Discourse demo audit](DISCOURSE-DEMO.md) records concrete source-level gaps
and a query-capture plan. No application boot or CVE audit has been performed;
there is no evidence-based calendar estimate for that demo yet.
