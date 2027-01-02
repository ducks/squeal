# Domains over text-compatible custom types

Slice 1350 uses the registered base OID to resolve a domain's physical
representation, casts, storage and output function. It accepts completed
text and varchar layouts only. The test compared 19 observations per
storage layout, including an ALTER TYPE storage change, ordinary and NULL
rows, casts and a server restart. Eleven existing storage checks also
matched PostgreSQL on each layout. Domain constraints, cascaded type
removal and other custom element layouts need separate coverage.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/base_domains.py
python3 tests/base_storage.py
make lint
```

These checks cover a subset of create_type behavior. The full upstream
file remains unqualified.
