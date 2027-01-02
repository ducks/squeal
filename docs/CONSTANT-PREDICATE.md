# Constant routine predicates

An ordinary partial B-tree index can use a zero-argument immutable
Boolean function with a literal result. Index construction evaluates
the function and captures its dependency. Replay rebinds the predicate
and verifies its compiled literal against index membership without
executing procedure commands. Constant true and false predicates cover
all or none of the inserted rows respectively.

This does not add arbitrary predicate functions or combine a function
predicate with a computed key. PostgreSQL 18.7 matched 16 observations
per WAL layout including restart, false and true functions, a volatility
failure and concurrent creation. Lint passed and the unit suite passed
516 tests with six ignored.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/constant_predicate.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
