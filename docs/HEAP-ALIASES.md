# Bind heap aliases by OID and protect dependent relations

Heap aliases resolve to the native heap handler. Child relations inherit the parent method unless overridden. A normal pg_depend edge protects stored relations on DROP ACCESS METHOD, with cascades following the parent hierarchy. Both WAL layouts matched 18 PostgreSQL observations including restart. Session defaults and custom index handlers remain separate.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/heap_aliases.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
