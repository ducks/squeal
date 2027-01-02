# Dropping custom base types and support functions

Slice 1353 walks the catalog in OID order for dependent routines and
domains, including domain references to base output and binary send
functions. DROP TYPE CASCADE removes dependent domains and the associated
array types on a staged catalog. Unsupported table dependencies still
prevent removal. The checks compare detail messages and catalog contents,
including absence of dropped routines and types after recovery. Fifteen
dependency observations and 24 support routine observations matched
PostgreSQL per storage layout. General cascading table changes remain
unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/base_dependents.py
python3 tests/type_support.py
make lint
```

These checks cover a subset of create_type behavior. The full upstream
file remains unqualified.
