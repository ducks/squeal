# Correlated scalar sort expressions

An inner query may need a field from the outer row solely to evaluate
a sort expression. Bound inner columns and standalone output aliases
take precedence over unqualified outer names. Captured fields use the
existing typed parameter path so a new distance can be computed per
outer row.

The existing limits on captured values and dependent scalar calls
remain in place. A parameterized GiST search and the corresponding
EXPLAIN plan are separate work.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/scalar_order.py
python3 tests/correlated_scalars.py
python3 tests/correlated_where.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 13 ordered scalar observations. The previous
unsupported-order assertion now compares the cardinality violation and
an ordered LIMIT result with PostgreSQL. All 55 correlated scalar and
16 correlated filter checks passed. Lint and 515 unit tests passed
with six ignored.
