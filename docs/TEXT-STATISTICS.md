# Collect statistics on integer and text column pairs

Both WAL layouts matched nine PostgreSQL observations each for
`python3 tests/text_statistics.py` and `python3 tests/default_statistics.py`.
Typed samples retain existing integer encoding and budget text payloads.
Planner estimates still use integer pairs only. Collection remains limited
to two ordinary heap columns.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/text_statistics.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
