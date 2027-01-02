# Preserve materialized view column aliases on refresh

Explicit materialized column names override the corresponding query
output names. Unspecified names retain the original labels. The existing
stored-query capture restrictions still apply.

Both WAL layouts matched all 13 live PostgreSQL observations.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/materialized_column_aliases.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
