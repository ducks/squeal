# Local buffer configuration

The session accepts integer block counts and common memory units, checks
the PostgreSQL range, and freezes the configured capacity on temporary
writes. The block size is 8192 bytes. This slice covers configuration.
Cursor pin accounting, reset-all behavior after initialization and exact
initialization timing for empty relations require further work.

`cargo fmt && cargo build --bin squeal && python3 tests/temp_buffers.py && make lint`
matched 32 PostgreSQL observations on each WAL layout.
Lint passed.
