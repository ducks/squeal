# Blank-padded pattern matching

A LIKE or ILIKE predicate over bpchar now compares the stored characters
including trailing spaces. The blank-insensitive equality operator keeps
its original semantics. Text in C collation can be cast to bpchar and
indexed with bpchar_ops. Its ordered index compares keys after trimming
spaces as required by the operator class.

The planner can render sequential LIKE scans with the original filter.
Using the bpchar operator class for selective bitmap pattern probes is a
separate step. Locale-aware matching outside the supported C behavior is
outside this scope.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/bpchar_like.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 31 PostgreSQL observations. Lint and 512 unit
tests passed with six ignored.
