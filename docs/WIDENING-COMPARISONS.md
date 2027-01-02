# Variable integer key comparison

Column comparisons again use a common width when binding mixed
integer operands. Explicit constant casts remain visible to
EXPLAIN. This keeps widening joins eligible for indexed matching
without relaxing the safeguards for narrowing casts.

The server unit suite at 03b0c9a9 passed 515 tests including the
widening join test. Six tests were ignored. An independent pagination
test still expected FETCH FIRST to be rejected after support landed.
Both WAL layouts matched 22 PostgreSQL 18.7 comparisons including a
bigint to integer join on tables exceeding the cross product limit.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/numeric_or_filter.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. The pagination test was corrected separately by slice 942.
