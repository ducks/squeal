# Enforce text foreign keys including self references

Foreign keys on plain text now use the same borrowed-value lookup
as integer and enum keys. Both operands must have the plain text
type. Cross-type character conversions remain unsupported.

Both WAL layouts matched 17 live observations including forward
references, missing parents, NULLs, restrictive deletes and catalog
operator identity.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/text_foreign_keys.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
