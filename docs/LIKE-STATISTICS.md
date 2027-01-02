# Rebind LIKE statistics to copied column positions

LIKE INCLUDING STATISTICS rebuilds supported pair definitions from
column names and assigns new object names. New tables begin without
samples. Source entries are independent of any copy.

Both WAL layouts matched 13 live PostgreSQL observations covering
dropped source columns, shifted target columns and omitted copies.
This slice covers the existing two-column statistics form.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_statistics.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
