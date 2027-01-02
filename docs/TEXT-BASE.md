# Variable-length base columns

Compared five declarations in each WAL mode against PostgreSQL 18.7.
All 54 observations per combination matched, including mixed defaults,
plain storage flags and reads after restart. A damaged text cell with
integer contents prevented recovery in the checkpoint check.

This covers plain text-backed storage. Eight-byte columns remain
unsupported, and width estimates without a cell still assume four bytes.

Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/base_int_storage.py && make lint
```
