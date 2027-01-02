# Detach foreign LIKE descriptors from local heap access

Both WAL layouts matched 29 PostgreSQL observations covering stored
generated columns, required attributes, copied statistics, checks, restart,
missing handler errors and cleanup. A single LIKE source is supported.
Foreign sequence defaults, handler execution and custom options remain
unsupported. The unchanged pinned test_setup and create_table_like replay
in pair-0pZCp0 still differs on psql formatting of FDW options, statistics
expressions, shadowed relations and other cases.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/foreign_like.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
