# Document materialized view checks

Seventeen checks matched PostgreSQL for stored queries, snapshot refresh, transaction rollback and dependencies. Concurrent refresh remains outside this slice.

Run `cargo build --bin squeal && python3 tests/materialized_views.py` and
`make lint test` inside nix-shell.
