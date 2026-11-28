# Measuring compatibility

The reference is the archive in upstream.toml. Never use whichever psql happens
to be on PATH for a scored run. Build upstream psql, libpq, pg_regress, fixtures
and reference postgres from the same source pin, and record tool identities.

## Runner contract

The Rust runner owns a disposable directory, loopback endpoint, database and
server lifecycle. It distinguishes `reference` and `squeal` modes in both paths
and report data. It must never default to a production connection URL or inherit
ambient PGHOST, PGPORT, PGDATABASE, PGSERVICE or PGOPTIONS without control.

Squeal's boolean profile creates an empty regression catalog through the server
CLI and passes --use-existing to pg_regress. Its report labels this provisioning
and the storage mode explicitly. The original SQL and expected outputs are
unchanged. Reports include the actual server executable SHA-256 and the upstream
driver's session settings: America/Los_Angeles, Postgres/MDY and postgres_verbose.

A report contains the upstream version/checksum, engine revision, dirty state,
build fingerprint, platform, locale/timezone/encoding, selection and prerequisite
closure, actual invocations, elapsed time, exit statuses, stdout/stderr, upstream
regression.diffs, and per-test status. Preserve artifacts on failure. Timeouts,
startup failures and crashes must not become successful or skipped tests.

Test results have two independent dimensions: origin (unchanged upstream,
adapted, differential, engine correctness) and status (passed, failed, blocked,
unsupported, not run). Only unchanged upstream passes enter the exact score.
No tests are counted as passing until an actual Squeal process runs them.

Report format 2 retains raw TAP outcomes separately from prerequisite-qualified
passes. Use `--profile core-diagnostic` for the complete schedule against Squeal.
A completed run with mismatches can still credit independent tests; failed or
omitted setup blocks dependent matches. Incomplete runs retain observations but
receive no credit. See [report fields](COMPATIBILITY-REPORTING.md).

`--profile transactions-probe` runs the unchanged transactions file without its
full prerequisite schedule. Its origin is `upstream_diagnostic_missing_prerequisites`
and it cannot contribute to the exact score, even if a future probe exits zero.
Use its retained errors and diff to classify missing behavior, not as proof that
the stock transaction suite or its prerequisites are supported.

## Setup matters

The pinned parallel_schedule starts with test_setup. Its SQL creates shared
fixtures and a tablespace, configures settings, grants schema access and runs
VACUUM. Later files can depend on those objects and on other test files.

pg_regress's --use-existing option suppresses its database and role creation.
It does not remove the setup dependencies. Use it only with recorded, equivalent
provisioning and distinguish selected standalone tests from a complete schedule
run. Do not label a custom smoke query an upstream test.

## Two different correctness questions

SQL compatibility: given the same schema, inputs and session configuration,
does the server produce the same observable behavior? Compare values, types,
column names, command tags, errors, SQLSTATEs, transactions and catalogs.

Engine correctness: can it survive process death, partial writes, disk exhaustion,
restarts, concurrent transactions and cancellation without violating its stated
contract? Exercise real files/processes and controlled faults. PostgreSQL's SQL
regressions do not establish those properties for a different storage engine.

Ordering, locale-sensitive output and floating-point behavior must be recorded
as compatibility decisions. Use upstream variant expectations where appropriate;
never add blanket output filters to turn mismatches into passes.
