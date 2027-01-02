# Isolate public heaps named after built-in catalogs

Both WAL layouts matched sixteen PostgreSQL observations for a LIKE
copy, a separately created public heap, qualified reads and writes,
built-in catalog precedence, restart and cleanup. Session name resolution
uses schema-qualified internal keys for those public heaps. Unqualified
catalog writes and unsupported prepared paths remain guarded. The
internal key prefix reduces the available identifier width.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/catalog_shadow.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
