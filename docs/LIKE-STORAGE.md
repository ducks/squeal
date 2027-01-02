# Copy column storage strategies through CREATE TABLE LIKE

Including STORAGE or ALL maps supported text, varchar and bytea
storage strategies to the copied columns by name. Excluding STORAGE
restores normal type defaults. Inheritance policy conflict detection
is separate.

Both WAL layouts matched all 13 PostgreSQL observations, including
catalog checks after dropping the source.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_storage.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
