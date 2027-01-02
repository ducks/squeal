# Skipping an invalid unique index

PostgreSQL 18.7 and Squeal matched all 33 observations per WAL mode.
The warning includes the schema, index, SQLSTATE and repair hint.
The checks repeat with client_min_messages at notice, warning and error
and inspect pg_index after each attempt. This covers standalone invalid
unique indexes. Failed concurrent replacement artifacts are separate work.

Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/invalid_unique.py && make lint
```
