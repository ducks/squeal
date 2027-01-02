# Parameterized OR index probes

Slice 998 plans nested loops over an integer B-tree leading key
compared with both an outer column and a literal. The index probes skip
duplicates and preserve the literal alternative for a null outer value.

11 observations agreed with PostgreSQL, including EXPLAIN and
duplicate and null outer keys. Lint passed. On base 82884746 the
unit suite had 515 passes, six ignored and one known range_walk
failure addressed separately in slice 967. Complex projections,
aggregates, other key types and more than two alternatives remain
outside this path.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/parameter_or.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
