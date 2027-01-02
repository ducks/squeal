# Floating distance sort order

Sequential ORDER BY with one floating distance expression reuses the
existing PostgreSQL-style partition sort. This also covers an output
alias bound to that expression. Equal values, null distances and
infinities can change partition placement together. Index distance
queues have separate ordering rules. SQL does not promise a unique
order within a tie without secondary keys.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/distance_sort.py
python3 tests/geometry_circles.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The previous stable sort differed on descending distance ties. Each
WAL layout now matched all ten observations including alias ordering
and restart. The existing 43 circle comparisons also passed.
Lint and 515 unit tests passed with six ignored.
