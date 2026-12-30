# Explicit Cartesian products (464)

CROSS JOIN binds two sources with a true condition. The materialized
executor uses the smaller side as its inner loop, choosing the left on
ties, then restores left-to-right column order. The existing row and
memory limits apply. SQL requires ORDER BY to guarantee row order.

Run with the pinned reference build in the project Nix shell.

```sh
cargo build --bin squeal && python3 tests/cross_join.py
make lint
```

All 14 observations matched PostgreSQL 18.7, including the upstream
interval comparison, aliases, chained joins, duplicates, NULL, empty
input and invalid ON and USING clauses. Both strict lint versions passed.
Lateral correlation is outside this slice. The interval regression
still needs dynamic PL/pgSQL expression execution.
