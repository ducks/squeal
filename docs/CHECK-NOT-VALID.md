# Enforce new writes under CHECK NOT VALID

NOT VALID bypasses the existing row scan while checking all future
writes. VALIDATE CONSTRAINT verifies old rows before publishing
the updated catalog. Validation is restricted to ordinary tables.
Copied constraints start validated on newly created empty heaps.

Both WAL layouts matched 17 live PostgreSQL observations including
retention of an existing violation through recovery.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/check_not_valid.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
