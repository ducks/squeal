# Conversion catalog OID lookup

The bootstrap descriptor for pg_conversion_oid_index existed, but the
engine registry lacked the entry for relation 2607 and index 2670.
Registration enables the existing catalog OID lookup and duplicate
validation. User-defined conversions are still unsupported.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/catalog_oid_indexes.py && python3 tests/conversion_catalog.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal generated_catalog_oid_indexes
RUST_MIN_STACK=8388608 cargo test --bin squeal recovered_grants
```

The live comparisons matched 15 catalog observations covering 18 OID
indexes, rollback and restart, plus 128 conversion descriptors and 128
procedure links. Both previously failing Rust checks passed.
