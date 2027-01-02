# Pseudo-types in persistent column definitions

Named table and composite fields reject unknown with PostgreSQL's
invalid table definition error, including the original field name.
Explicit pg_catalog qualification and quoted type names are supported.
The expression type resolver is unchanged.

Both WAL layouts matched 18 PostgreSQL observations across restart,
including missing types and a valid column named unknown. This check
covers CREATE TABLE and composite CREATE TYPE. ALTER TYPE and untyped
expression casts are outside this change.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unknown_column_types.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
