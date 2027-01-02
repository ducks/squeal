# Reject misplaced USING and preserve empty SELECT INTO lists

SELECT INTO can store rows of zero columns. Misplaced USING in SELECT INTO and CREATE SEQUENCE reports syntax errors at the offending token. Both WAL layouts matched 15 PostgreSQL observations including restart. Other sequence storage providers remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/invalid_using.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
