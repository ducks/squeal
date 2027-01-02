# Change table and materialized view storage methods

ALTER TABLE and ALTER MATERIALIZED VIEW rebuild stored rows on a change of native heap method. Partitioned roots update metadata only. DEFAULT clears the root method. A repeated request fails only after the first actual change. Both WAL layouts matched 15 PostgreSQL observations including restart. Session method selection and non-native providers remain separate.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/alter_method.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
