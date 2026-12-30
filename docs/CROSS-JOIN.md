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

## Source width and projection (467)

The former wide-table test expected an error for two 85-column inputs
because the parser lacked explicit CROSS JOIN syntax. The test now
checks the actual first and last projected values. Four 128-column
sources succeed. Projecting 513 columns or attaching one more source
column raises 54000. The existing snapshot byte-limit assertions still
run. No execution limits or upstream files changed in this follow-up.

```sh
RUST_MIN_STACK=8388608 make test
make lint
```

Both wide-table checks passed in the integrated suite of 490 Rust and
26 Python unit tests. Strict lint passed on Rust 1.86 and 1.99.1.
