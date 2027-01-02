# Analyzed BRIN bitmap scans

For a simple BRIN bitmap scan, EXPLAIN ANALYZE executes the same candidate
scan as SELECT. Each visited block contributes once to the lossy block
count. Rows passing the recheck and rows rejected by it are counted
separately. As in PostgreSQL 18.7 bringetbitmap, the bitmap index node
reports ten tuples per lossy page. The heap node reports actual matches.
Interval constants in plan text now follow the session's interval style.

This implementation accepts column projections with a single indexed
condition and timing, costs, buffers and summary disabled. It rejects
unsupported targets and expression projections. Squeal's page packing
can differ, and instrumentation counts pages with live candidates.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/brin_analyze.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 21 PostgreSQL 18.7 observations, including
a fully pruned range, a lossy miss, successful rechecks, an interval
in postgres_verbose style and scans after recovery. An unsupported
computed projection is rejected. The complete brin_multi regression
also needs the separate multi-range operator classes in slice 729.
Lint passed. The binary suite passed 512 tests with 6 ignored.
