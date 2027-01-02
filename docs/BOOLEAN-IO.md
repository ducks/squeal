# Boolean shell type I/O

The default variable-length declaration preserves the PostgreSQL 18.7
catalog layout while resolving boolin and boolout as internal routines.
These definitions can be created, inspected and dropped. Column storage
for a variable-length declaration with boolean I/O is rejected.

All 13 catalog and dependency observations per WAL mode matched, along
with five sets of 54 base storage comparisons per mode. Lint passed.
Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/boolean_io.py && python3 tests/base_int_storage.py && make lint
```
