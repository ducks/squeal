# Expand LIKE against views and composite types

View output columns and stand-alone composite fields now provide
resolved names and types to LIKE. Copies do not depend on the
original object. Sequences report the unsupported relation kind.
Views retain the existing stored-query limitations.

Both WAL layouts matched 15 live PostgreSQL observations including
copies surviving DROP VIEW and DROP TYPE.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_descriptors.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
