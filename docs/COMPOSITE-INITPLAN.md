# Scalar subqueries in composite probes

A scalar expression without a row source can supply an integer
search value alongside literal alternatives. The executor uses
the existing scalar subquery cache and skips null targets for a
strict equality probe. EXPLAIN reports the argument reference and
its initialization plan.

Both WAL layouts matched 25 PostgreSQL 18.7 observations. Those
include arithmetic, typed nulls, index scans and restart. Correlated
expressions remain outside this optimization.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/composite_or.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
