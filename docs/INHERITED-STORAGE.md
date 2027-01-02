# Merge inherited storage strategies with copied attributes

Compare parent storage choices for text, varchar and bytea fields
and retain explicit strategies in child tables. Matching strategies
merge by name. Incompatible choices report the conflicting parameters.

Both WAL layouts matched all 12 live PostgreSQL observations including
notices before conflict errors and grandchild metadata.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/inherited_storage.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
