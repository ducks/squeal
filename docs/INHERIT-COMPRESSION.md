# Propagate compression policies through table inheritance

Merge explicit PGLZ policies with local and inherited column
definitions. Reject inconsistent methods after emitting the merge
notice. Keep execution notices preceding an error while discarding
the failed catalog changes.

All 12 live PostgreSQL checks passed on both WAL layouts. The checks
and lint included the SQL engine call-site fix from slice 1067.
Recursive ALTER COLUMN SET COMPRESSION remains unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/inherit_compression.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
