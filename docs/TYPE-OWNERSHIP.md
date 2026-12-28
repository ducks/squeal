# User type and function ownership

A switched role with CREATE on public can create enums, supported ranges,
composite types and zero-argument void PL/pgSQL functions with an empty
block. Switched-role replacement and arbitrary PL/pgSQL bodies remain
outside this subset. User ranges with subtype int4 preserve open and
closed bounds, since no canonical function is installed.

The catalog tracks the owner by object OID. New composite types receive a
separate relation OID. Their pg_type.typrelid references a pg_class row
of kind c, with both owners read from the same grant catalog. Older
composite definitions without a relation identity retain typrelid zero.

REASSIGN OWNED transfers object owners. DROP OWNED removes owned
relations before functions and types, checking dependencies before
removal. More general topological ordering across dependent types and
routines remains out of scope.

Run `python3 tests/type_ownership.py` and `python3 tests/user_ranges.py`
against the pinned PostgreSQL 18.7 build after building squeal.

The paired checks matched on 30 ownership observations and 41 range
comparisons per layout. Unchanged pg_regress test_setup and dependency
passed together against the native server.
