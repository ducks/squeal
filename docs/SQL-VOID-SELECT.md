# Scalar queries in SQL void functions

The scalar compiler now evaluates the projection with the supplied
arguments and discards its value. Runtime errors from that evaluation
still reach the caller. A successful scalar SELECT returns a null field
with the void type OID. Existing CTAS bodies keep their utility path.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/sql_void_select.py
python3 tests/ctas_functions.py
make lint
```

PostgreSQL 18.7 matched 16 observations per WAL layout including division
by zero and 17 CTAS checks. This covers scalar bodies. General SQL script
execution and arbitrary table scans remain unsupported.
Lint passed.
