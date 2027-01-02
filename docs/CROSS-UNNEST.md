# Bind correlated CROSS JOIN functions against the left input

Both WAL layouts matched nine PostgreSQL observations for per-row
WITH ORDINALITY expansion of a nullable array and statistics key vectors.
Explicit CROSS JOIN now binds and evaluates table functions using the
preceding join columns. Outer lateral joins and functions referencing
earlier comma sources inside nested joins remain outside this slice.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/cross_unnest.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
