# Aggregate DDL diagnostics

Legacy CREATE AGGREGATE parses BASETYPE, STYPE, SFUNC, FINALFUNC and a
string INITCOND. BASETYPE ANY gives the transition function only its state
argument. A concrete input adds a second argument. The transition result
must match STYPE. The final function receives only the state.

Lookup uses exact signatures from the operator and builtin procedure
inventories, a small set of arithmetic and text signatures from pg_proc.dat,
and the live catalog of SQL functions. DROP AGGREGATE distinguishes missing
signatures from matching scalar functions. Builtin aggregate names use the
same inventory as FILTER and are protected from removal.

## Scope

Squeal still rejects aggregate creation and removal. No catalog entries
are installed. The extra arithmetic signatures are only for DDL validation.
Overload coercion, strictness and initial value conversion, polymorphism,
ordered sets, modern definition syntax, IF EXISTS and builtin aggregate
overload diagnostics are outside this slice.

## Validation

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/aggregate_ddl_errors.py && python3 tests/syntax_diagnostics.py'
```

All 22 aggregate probes matched PostgreSQL 18.7 on SQLSTATE, message and
character position, including the eight aggregate errors from errors.sql.
Six Squeal-only unsupported statements returned 0A000. Follow-up probes
found no newly created aggregate and successfully called both the SQL
function and builtin sum. The 36 general syntax comparisons passed.
This evidence covers individual statements only.
