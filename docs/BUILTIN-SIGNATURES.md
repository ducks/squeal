# Built-in procedure signatures

Run `cargo build --bin squeal && python3 tests/builtin_signatures.py`
in `nix-shell`. The five queries matched PostgreSQL 18.7. They compare
14 pg_proc fields for 18 procedure identities, check regtype and argument
vector output and evaluate all six numeric abs overloads.
The final two queries compare ordered row bounds on pg_proc.

The inventory covers these overloads plus Boolean equality and inequality,
the input validation functions, enum endpoints and ranges, pg_get_expr,
pg_table_is_visible and pg_partition_ancestors. Input functions and stored
routines retain their existing catalog rows. The complete PostgreSQL
routine inventory and the composite name, arguments and namespace index
remain outside this slice.
