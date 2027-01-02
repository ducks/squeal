# Copy explicit compression policies through CREATE TABLE LIKE

LIKE now respects INCLUDING and EXCLUDING COMPRESSION as well as ALL.
Only column policy is copied. Existing restrictions on supported
compression methods still apply.

Both WAL layouts matched all 9 live PostgreSQL observations.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_compression.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
