# Document bare range partition checks

Ten checks matched PostgreSQL for empty range roots, key errors, catalog identity and failed inserts. Child routing remains outside this slice.

Run `cargo build --bin squeal && python3 tests/partition_keys.py` and
`make lint test` inside nix-shell.
