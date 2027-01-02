# Parameterized integer index scans

A dependent scalar subquery can use a covering integer B-tree when
its leading key equals an outer integer parameter with optional
constant arithmetic. The inner scan computes that argument once and
searches the ordered key directory. A covering aggregate outer scan
can use the same directory to feed the scalar expression.

Both WAL layouts matched 16 PostgreSQL 18.7 observations including
two parameterized plans, counts, cardinality error and restart.
Existing subquery invocation limits still apply. The optimized path
requires plain integer columns and default index ordering.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/correlated_integer.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
