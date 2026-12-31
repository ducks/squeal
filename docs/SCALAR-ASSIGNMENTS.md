# Scalar PL/pgSQL assignments

Slice 565 extends local blocks to scalar functions with a final RETURN
expression. DECLARE evaluates initializers in order on each invocation.
Locals start as SQL NULL. Named inputs and positional arguments refer to
the caller's evaluated values. Initializers accept DEFAULT, = and :=.
The scalar slot types now include integer widths, numeric, real and
double precision. Numeric constants can initialize double precision
variables.

A parenthesized SELECT or supported WITH query can supply an assignment.
The binder resolves visible variables to typed parameters and rejects an
ambiguous reference if a source column has the same name. A positional
argument cannot read a local slot. Each execution binds the stored query
to the visible part of this invocation's frame. Zero rows yield NULL.
More than one row raises 21000. Multiple output columns fail validation.
Calls reuse the existing query executor and obey its statement deadline
and row limits.

## Verification

Run in the Nix shell after preparing the pinned PostgreSQL reference.

```sh
cargo build --bin squeal
python3 tests/scalar_assignments.py
python3 tests/scalar_blocks.py
python3 tests/dynamic_scalar.py
make lint
```

The assignment test compares initialization, generated inputs, WITH scans,
IF branches, cardinality errors and return values with PostgreSQL 18.7,
then repeats calls after restarting the native server. It checks native
rejections separately, since compilation and execution can report
errors at different times.

All 18 assignment checks, 24 scalar block statements and 22 dynamic
expression comparisons matched. The four native rejection cases,
restart checks and lint passed.

## Limits

This slice restricts query inputs to generated series, derived tables and
expressions without a relation. It does not provide access to user tables,
arbitrary nested subqueries, set operations, mutable input parameters or
early RETURN inside an IF branch. The existing separate handler still
handles the narrow EXECUTE INTO form. Implicit conversions remain bounded,
including routine overload selection. The complete upstream random file
requires additional functions and window arithmetic and is measured
separately.
