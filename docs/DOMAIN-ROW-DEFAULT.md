# Defaults for domains over composite types

Slice 1365 supports composite string literals and rows of integer constants as
domain defaults. Inputs are validated at creation and on reopening.
Missing INSERT columns and UPDATE SET DEFAULT obtain the domain value
when no column default overrides it. The catalog exposes the deparsed
expression and rejects changes to the underlying row layout.

Each storage layout matched 19 observations including both input forms,
malformed input, writes, catalog deparsing, dependency errors, restart
and cleanup. Twelve default-free domain observations also matched per
layout. Other row expressions, nested domains and array defaults remain
unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/domain_row_default.py
python3 tests/domain_null.py
make lint
```

These checks cover a subset of alter_column_type behavior. The full upstream
file remains unqualified.
