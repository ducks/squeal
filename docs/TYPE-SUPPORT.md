# Base type support routines

Slice 1351 resolves varchar binary send and receive functions by signature,
validates the stored identities during recovery and follows linked
functions through DROP and temporary-table catalog copies. The catalog
preserves supported type modifier, analysis and subscript handler identities.
The paired array inherits the registered modifiers. Domain output and
send follow the base while input and receive remain domain-specific.

All 24 support checks, 11 storage checks and 19 custom domain checks
matched PostgreSQL per storage layout. These cover transaction rollback,
staged updates, catalog rows, actual sender output and restarts. The
analysis and subscript links do not implement arbitrary callback execution.
The upstream replay still differs for function modifiers and DROP details.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/type_support.py
python3 tests/base_storage.py
python3 tests/base_domains.py
bash scripts/index-prerequisites.sh target/debug/squeal test_setup create_type
make lint
```

These checks cover a subset of create_type behavior. The full upstream
file remains unqualified.
