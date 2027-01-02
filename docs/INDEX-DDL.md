# Index DDL inside PL/pgSQL

Slice 1004 parses volatile void DROP INDEX functions and immutable
integer wrappers that PERFORM a zero-argument call then return their
input. Standalone invocations run through the ordinary command executor
with transaction rollback and IF EXISTS behavior. Other expression
contexts reject these writes. Index maintenance is handled separately
in 1005.

13 new comparisons, 22 existing index maintenance observations, 15
routine maintenance checks and 26 routine INSERT checks agreed with
PostgreSQL. Lint passed.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/index_ddl.py
python3 tests/routine_indexes.py
python3 tests/routine_maintenance.py
python3 tests/routine_inserts.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
