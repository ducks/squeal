# Pass materialized view storage selection through CTAS

Both WAL layouts matched thirteen PostgreSQL observations covering
heap selection with and without data, rejected index methods, refresh,
recovery and catalog identity. The existing restrictions on captured
materialized views and native table access methods still apply.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/materialized_method.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
