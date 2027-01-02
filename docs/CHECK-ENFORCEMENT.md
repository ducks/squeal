# Track CHECK enforcement across writes and catalog recovery

Inline and named CHECKs can specify ENFORCED or NOT ENFORCED.
Retain constraints in pg_constraint and compile their expressions
for validity. Only active constraints apply to rows. LIKE and
inheritance retain the flag. ALTER CONSTRAINT is still unsupported.

Both WAL layouts matched 21 live PostgreSQL observations including
catalog status, constraint definitions, inserts and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/check_enforcement.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
