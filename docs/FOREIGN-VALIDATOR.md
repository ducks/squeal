# Store the builtin foreign wrapper validator and allow empty foreign tables

The PostgreSQL wrapper validator accepts the empty option sets supported by Squeal. Its catalog OID survives restore and clears on DROP. Zero-column descriptors remain separate from heap storage. Both WAL layouts matched 13 PostgreSQL observations including restart. Foreign options, handlers and arbitrary validator routines remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/foreign_validator.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
