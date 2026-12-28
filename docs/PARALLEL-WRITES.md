# Explain table creation from prepared selects

Unchanged write_parallel passed after test_setup. Twenty-six paired checks matched PostgreSQL. Parallel grouping supports unfiltered single-table length keys with bounded workers. Concurrent refresh requires an ordinary unique index and preserves old snapshots under the existing writer lock. EXPLAIN of prepared table creation supports parameterless queries.

Run `cargo build --bin squeal && python3 tests/parallel_writes.py` and
`make lint test` inside nix-shell.
