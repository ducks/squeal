# DDL in a PL/pgSQL boolean function

A volatile PL/pgSQL function may contain a single DROP DOMAIN or
ALTER TABLE ALTER COLUMN TYPE command followed by RETURN true or
RETURN false. The parser stores the original body and validates its
structure again at recovery. The routine exposes its target and action
before execution so a caller holding a relation open can check conflicts.
Failures include the statement text, routine signature and line number.

A standalone simple SELECT under the bootstrap role and public search
path binds the overload, evaluates the arguments, honors STRICT and runs
the command in the caller's transaction. A scalar expression without a
writable execution context rejects the command. This slice relies on the
ordinary DDL executor for target resolution and supported changes. ALTER
execution requires the corresponding column conversion support. Named
routine arguments in ALTER, general procedural control flow, variable
substitution and multiple commands remain unsupported.

The PostgreSQL 18.7 comparison matched 21 observations on each WAL layout.
These include both function definitions from stats_import, overloaded
calls, null handling, pg_proc source, domain removal, rollback, restart
and the error context on a repeated drop. Native checks reject a trailing
command and nested DDL. The routine INSERT, index maintenance, scalar
block and domain function suites matched 26, 22, 24 and 25 observations
respectively. Lint passed. This slice does not claim a whole upstream file.

```sh
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 nix-shell --run 'cargo fmt && cargo build --bin squeal && for t in routine_ddl routine_inserts routine_indexes scalar_blocks domain_functions; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 nix-shell --run 'make lint'
```
