# Scalar SQL functions

A SQL routine stores one scalar SELECT plus its argument names, types,
return type and execution attributes. The binder resolves named arguments
and positional references against the same typed inputs. A call evaluates
each argument once. STRICT skips the body if any input is NULL.

```sql
CREATE FUNCTION bump(value int, step bigint) RETURNS bigint
AS $$ SELECT value + $2 $$ LANGUAGE SQL STRICT IMMUTABLE PARALLEL SAFE;
SELECT bump(3, 2), bump(3, NULL);
DROP FUNCTION bump(int, bigint);
```

The current subset supports up to 16 arguments of boolean, smallint,
integer, bigint, bytea and text types, with the same choices for the result.
See [SQL RETURN](SQL-RETURN.md) for overloads. CREATE OR REPLACE preserves the
function OID and requires the same argument types and return type.
The catalog records strictness, immutable/stable/volatile and parallel
safety. Execution remains serial.

Bodies can use literals, argument references, scalar casts, supported
integer and boolean expressions, comparisons, coalesce, nullif,
greatest, least, length and lower. SQL functions validate at creation
and recovery even with check_function_bodies disabled. The registry
allows 256 functions and aggregates combined and 64 KiB per body. It rejects table queries,
multiple statements, stored view dependencies, security definer and
dynamic libraries. [Nested and recursive calls](SQL-RECURSION.md)
use bounded evaluation.

## Verification

```sh
cargo build --bin squeal
python3 tests/sql_functions.py
python3 tests/check_function_bodies.py
make lint test test-routines
```

The initial SQL function suite matched 48 observations on PostgreSQL 18.7,
including the two partition helpers, named and positional arguments,
NULL and overflow behavior, result fields, catalog rows, parameter
inference and a readback after restarting Squeal.

Running unchanged test_setup.sql with the [COPY directory setup](COPY-DIRECTORY.md)
created both partition helpers. Against that database this query returned
45, 2 and NULL.

```sql
SELECT part_hashint4_noop(3,42), part_hashtext_length('雪柳',10),
       part_hashtext_length('abc',NULL);
```

The initial run failed on operator classes, C functions and the overloaded
SQL RETURN form. The later [RETURN check](SQL-RETURN.md) covers both
fipshash signatures.

## Polymorphic arguments

A scalar SQL function can use anyelement for one or more parameters and
optionally its result. A known argument determines the common type.
Unknown literals then coerce to that type. Inconsistent types raise 42883
and an entirely unknown set of polymorphic arguments raises 42804.

The registry checks the shape of a polymorphic SELECT at creation and
binds it to concrete types on invocation. Nested calls use the current
definition after replacement. The supported scalar types and anonymous
records can pass through an identity function. This does not implement
PostgreSQL C modules, named composites or the anycompatible family.

Run python3 tests/anyelement.py after building the server to compare
calls and errors with PostgreSQL and verify recovery after a restart.
