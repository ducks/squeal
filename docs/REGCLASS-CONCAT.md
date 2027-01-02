# Concatenate text and visible relation identifiers

The text concatenation operator uses the existing regclass output conversion on either side. Both WAL layouts matched nine PostgreSQL observations across restart, including null propagation and a missing object ID. Other polymorphic concatenation inputs remain separate.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/regclass_concat.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
