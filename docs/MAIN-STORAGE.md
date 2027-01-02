# Keep MAIN attributes inline until the page limit

ALTER COLUMN SET STORAGE MAIN now persists the policy for text,
varchar and bytea. Large values are compressed when possible.
The heap only externalizes MAIN values after eligible EXTERNAL
attributes and when needed to fit the page. Existing heap estimates
for small inline values and alignment after externalization remain
approximate.

Both WAL layouts matched 9 live PostgreSQL observations including
attribute metadata, changes to EXTENDED and compression lookup.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/main_storage.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
