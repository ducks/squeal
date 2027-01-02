# Formatted PL/pgSQL table snapshots

Slice 862 compiles a single EXECUTE format command in a volatile PL/pgSQL void function with named text inputs. The formatter uses the ordinary SQL argument and quoting rules. The parser accepts a single CREATE TABLE AS statement at execution time and the current transaction handles its writes.

All 17 observations matched PostgreSQL 18.7, including partition tree snapshots, quoted output names, duplicate table detection and transaction rollback. The slice does not cover arbitrary dynamic DDL or procedural control flow.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/format_ctas.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
