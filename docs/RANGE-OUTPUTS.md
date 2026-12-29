# Named SQL outputs

Slice 421 stores the output name, type and corresponding input position
for each INOUT argument. Function identity and positional references count
only inputs. Polymorphic resolution applies to every declared output using
the same bindings as the input arguments. Calls execute through the SQL
routine registry, including its permissions, evaluation limits and strictness.

The supported body is a single SELECT of scalar expressions without a
source or filter. Multiple outputs form a typed record. A TABLE result
also uses a record internally when it has just one column. This preserves
the distinction between a row containing NULL and a strict function skipped
for a NULL argument. The FROM executor exposes named fields and applies
the existing row and byte budgets.

This slice excludes general set queries, multiple statements, anonymous
outputs, schema-qualified user functions in FROM, full pg_proc argument
mode metadata and explicit LATERAL for these SQL routines.

## Checks

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/range_outputs.py && python3 tests/range_polymorphism.py && python3 tests/routine_integration.py'
TMPDIR=/tmp nix-shell --run 'make lint'
```

All 38 observations matched PostgreSQL 18.7, including 13 unchanged
statements from the OUT/INOUT/TABLE section of rangetypes.sql. Additional
queries covered compatible array promotion, implicit lateral inputs,
one-column NULL versus empty strict results, aliases, filters, concrete
record projections, identity casts on ranges, and restart. The comparison
checks row contents, field names and types, completion tags, SQLSTATE,
messages, hints, details and positions. The earlier 47 scalar polymorphism
checks and routine integration checks also passed. These focused results
do not count as a whole regression file pass.
Strict lint passed.

## Range call binding (428)

From the Nix shell with the pinned reference build, run

```sh
cargo build --bin squeal && python3 tests/enum_functions.py && python3 tests/range_outputs.py
make lint
```

All 51 range output observations and 23 enum function observations matched
PostgreSQL. A scalar FROM routine alias returns its value even when its OUT
column has a different name. A one-column table still yields a record.
Range domains resolve through their base range for anyrange calls and
invalid inputs still fail the domain check. The enum checks cover overload
selection with untyped literals. PL/pgSQL retains its existing anyenum
support. Other polymorphic PL/pgSQL signatures remain unsupported.
