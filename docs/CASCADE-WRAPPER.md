# Cascade foreign wrapper and server drops to dependent objects

Both WAL layouts matched 26 PostgreSQL observations covering RESTRICT,
CASCADE notices for a server and its foreign table, rollback, restart,
and permanent removal. Multiple dependents use deterministic catalog
name order. PostgreSQL creation ordering for larger cascades and foreign
objects outside the supported local registry remain unverified.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/cascade_wrapper.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
