# Persistence restrictions on partitioned tables

Partitioned tables reject the UNLOGGED modifier. ALTER TABLE resolves
the target relation for SET LOGGED and SET UNLOGGED, rejecting partitioned
roots with PostgreSQL's wrong-object diagnostic. Physical heap conversion
remains explicitly unsupported.

Both WAL layouts matched ten PostgreSQL observations including all three
partition methods, unchanged root metadata and restart.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/partitioned_persistence.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
