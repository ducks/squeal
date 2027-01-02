# Render access method identities in object descriptions

Six PostgreSQL observations matched in both WAL layouts. The method
registry is snapshotted by OID for pg_describe_object alongside built-in
methods. The test includes a quoted alias, restart and drop. Only class
pg_am at subobject zero is added here.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/method_description.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
