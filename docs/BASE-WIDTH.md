# Four-byte base types

PostgreSQL 18.7 matched all 33 storage observations per declaration
and WAL layout. Both explicit option orders and the existing LIKE
form ran through checkpoint and restart, including corrupted row
rejection. Fixed lengths other than four and fixed pass-by-reference
storage remain unsupported here. Type defaults need separate work.

Lint passed. Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and
CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/base_int_storage.py && make lint
```
