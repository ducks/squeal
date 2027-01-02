# Type modifiers in internal varchar functions

Slice 1352 uses the registered varchar type modifier input to validate
routine declarations. Argument and result identities discard the width.
The internal lower function transforms text using the C locale. A custom
input without a collation raises SQLSTATE 42P22 and a strict NULL call
returns NULL. All 18 observations and 14 existing modifier checks matched
PostgreSQL per storage layout. These include a longer result than the
declared width, invocation after restart and DROP by argument identity.
General custom collations and table-column width coercions are outside
this scope.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/varchar_lower.py
python3 tests/base_typmods.py
make lint
```

These checks cover a subset of create_type behavior. The full upstream
file remains unqualified.
