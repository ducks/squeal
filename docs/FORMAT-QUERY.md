# Formatted PL/pgSQL return queries

Slice 863 binds a single RETURN QUERY EXECUTE format command over tables and joins when each input is a literal text argument. The regular SQL parser handles format output, including quoted relation names. The derived source checks columns against the declared result types.

All 18 PostgreSQL 18.7 observations matched. The checks include snapshots from two different relation names, a changed OID after concurrent index replacement, joins with pg_class and dropping the functions. Dynamic row arguments, generated function sources, unions and multiple commands remain outside this slice.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/format_query.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
