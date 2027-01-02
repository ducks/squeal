# Base type dependency errors

Compare both routine drops and the type drop before and after restart.
On PostgreSQL 18.7 the primary message, detail, hint and SQLSTATE
include the same dependent functions in creation order. CASCADE
removes both routines on type drop. More complex dependencies through
tables and operator classes keep their existing restrictions.

Run inside nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/base_dependencies.py && python3 tests/base_int_storage.py && make lint
```
Lint passed. All 11 dependency and five sets of 45 storage observations matched per WAL mode.
