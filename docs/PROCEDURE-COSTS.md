# Procedure costs and planner support

pg_proc now publishes proowner as an OID, procost and prorows as real
values and prosupport as regproc. Builtin estimates follow the pinned
pg_proc.dat values, including the visibility functions and partition
ancestors. User routines use the default cost of 1 for C and internal
functions and 100 for SQL and PL/pgSQL. User set-returning routines
default to 1,000 estimated rows. Ownership follows the role catalog,
including reassignment, rollback and restart.

The two count signatures link to int8inc_support. The array subscript
handler links to array_subscript_handler_support. Both planner routines
have catalog-only internal signatures generated from PostgreSQL 18.7.
The engine does not execute those callbacks or use these estimates for
plan selection. Explicit COST, ROWS and SUPPORT clauses and complete
builtin coverage remain outside this slice.

Run in the Nix shell against the prepared reference build

```sh
python3 tests/type_metadata.py --write
cargo build --bin squeal
python3 tests/routine_languages.py && python3 tests/type_metadata.py && python3 tests/type_sanity.py
python3 tests/reg_aliases.py && python3 tests/init_privs.py && python3 tests/builtin_signatures.py
python3 tests/type_ownership.py && python3 tests/regress_module.py
make lint
```

The live comparison matched metadata for 688 registered builtins and
seven user routines including restart. All 12 selected unchanged
opr_sanity statements matched. The three support links also matched in
a positive self-join. Adjacent checks matched 79 type, 66 alias, 40
privilege, five signature, 36 ownership and 78 module observations.
Strict lint passed. No complete upstream regression file is claimed.
