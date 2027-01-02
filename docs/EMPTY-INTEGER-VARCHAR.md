# Integer and varchar changes on empty heaps

An empty table can now change an integer column to varchar and use a
bound integer USING expression to convert it back. The existing conversion
path checks dependencies, invalidates affected statistics and ensures TOAST
metadata as needed. Populated heaps stay outside this scope.

Both WAL layouts matched 15 PostgreSQL observations across restart,
including column type OIDs, typmods and integer writes after conversion.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/empty_integer_varchar.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
