# Persist catalog identities for built-in access method aliases

Eleven PostgreSQL observations matched on both WAL layouts for heap
and GiST aliases, malformed handler signatures, return type diagnostics,
duplicate names, restart, catalog rows and drops. Only built-in handlers
can be registered. This step establishes the catalog lifecycle. Selection
of these aliases for relation storage and index opclasses is separate.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/access_methods.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
