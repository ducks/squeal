# Keep unlogged rows out of WAL and checkpoints

Eleven checks matched PostgreSQL on each WAL layout. Forced restarts also verified row loss, index survival, persistent table data and serial reset. Squeal treats process restarts as crash recovery and has no clean shutdown checkpoint for unlogged data. Unlogged CTAS is unsupported.

Run `cargo build --bin squeal && python3 tests/unlogged_tables.py` and
`make lint test` inside nix-shell.
