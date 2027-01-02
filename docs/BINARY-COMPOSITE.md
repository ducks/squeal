# Binary fields in named composite types

Slice 1157 allows bytea fields in the same descriptor checks used for
creating and restoring composite values. Ten observations matched
PostgreSQL on each of the append and preallocated storage layouts,
including empty, NULL and embedded zero bytes and a server restart.
The existing 12 base composite checks also passed in both layouts.
This slice adds no tuple version checks or type-change semantics.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/binary_composite.py
python3 tests/base_composite.py
make lint
```

These checks cover a subset of attribute_version behavior. The full upstream
file remains unqualified.
