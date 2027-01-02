# Temporary schema lookup

Slice 866 exposes the active session's temporary namespace through pg_my_temp_schema(), pg_namespace, pg_class and regnamespace conversion. Its name uses the reserved catalog OID as the pg_temp_ suffix. An aborted first creation discards the namespace. It survives removing the last table and remains private to the session.

All ten compared statements matched PostgreSQL 18.7. Additional assertions cover a second session, name roundtrips, namespace lifetime and SQLSTATE 3F000 for the literal pg_temp alias. For invalid regnamespace input Squeal emits the error after the row description, while PostgreSQL fails during analysis. Other sessions' private schemas remain hidden. All 15 temporary cascade comparisons also passed.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/temp_namespace.py
python3 tests/temp_cascade.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.

Lint passed. The initial unit suite on 7fd292d7 reported an unrelated
assertion failure in pagination_preserves_schema_errors_and_resource_limits.
The baseline expects FETCH FIRST to fail after support was added.
