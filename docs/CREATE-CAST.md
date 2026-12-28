# Scalar user-defined casts

A shell type reserves its public name and OID. Completion checks the internal
input and output signatures against the declared representation. The supported
pairs are strict immutable textin/textout for variable length data and
int4in/int4out for four-byte data. No external code runs.

Binary casts require matching representations. Integer and real values use
their exact 32-bit patterns, including signed zero. WITH INOUT converts through
the source output and target input. Function casts execute a registered unary
SQL function and can use an implicit binary cast for the return value. Only
implicit casts participate in function argument resolution.

The catalog persists handlers and casts by OID. The pg_cast and pg_depend
relations expose user-defined casts and their normal dependencies on custom
types, functions and result conversions. pg_describe_object supports those
object kinds. DROP FUNCTION CASCADE removes direct cast dependents. DROP TYPE
CASCADE handles internal I/O functions and casts. More complex dependencies
can prevent a drop.

## Bounds and checks

The registry supports up to 128 base types and 256 casts within existing
catalog limits. Supported endpoints are these scalar types, text, integer
and real. Base types in stored table columns, assignment casts, general
internal functions and a complete builtin dependency graph are out of scope.

Run tests/create_cast.py against PostgreSQL 18.7 and both storage layouts.
It checks equivalent conversions with different object names, dependency
metadata, rollback, restart and cascading cleanup. The upstream create_cast
script runs unchanged through pg_regress.
