# Base type defaults

The type retains a numeric or string literal in pg_type.typdefault and
decodes it with the type input layout when needed. A column default
takes priority. Explicit NULL remains NULL.

PostgreSQL 18.7 matched 45 observations in each of five definitions
per WAL layout, including inserts, UPDATE SET DEFAULT and restart.
The explicit storage tests use int4-backed types. Text-backed columns,
arbitrary expressions and signed unquoted literals remain outside this
slice.

Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/base_int_storage.py && make lint
```
