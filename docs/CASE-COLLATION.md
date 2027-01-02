# Bind conditional text collation and correlated alternatives

Text CASE expressions support C byte ordering, including nested scalar projections. Conditional scalar subqueries use parameterized inner plans so they can see outer references with a table scan. Both WAL layouts matched eight observations across restart including a type mismatch. Locale-specific ordering and arbitrary nested projections remain outside this change.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/case_collation.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
