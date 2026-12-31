# Variadic SQL functions

The catalog keeps the declared array argument and its variadic mode. Calls
expand that argument for overload resolution, then construct one typed array
for execution. The explicit VARIADIC form passes an array directly. Fixed
signatures take precedence over identical expanded signatures.

The SQL routine compiler can project one MIN or MAX over the first dimension
of generate_subscripts, optionally inside LEAST or GREATEST. The existing
subscript executor supplies the actual array indexes, including nondefault
lower bounds. Empty inputs and all-null inputs yield a null reduction.

## Evidence

Run in nix-shell from the repository root.

```sh
cargo build --bin squeal && python3 tests/variadic_routines.py
python3 tests/range_polymorphism.py && python3 tests/multirange_polymorphism.py
make lint
```

All 24 variadic observations matched PostgreSQL 18.7 on result column names,
types, rows and SQLSTATE. Four calls were checked again after restarting
Squeal. The 47 range and 50 multirange observations matched. Lint passed.

Variadic declarations are limited to scalar SQL routines with an array
as the last input and at most 16 arguments after expansion. The subscript
reduction accepts one source and no grouping, ordering or filter. User-defined
aggregate DDL and execution require independent verification.
