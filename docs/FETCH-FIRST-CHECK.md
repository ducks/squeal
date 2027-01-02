# FETCH FIRST pagination check

The pagination test now checks the first ordered value and SELECT
row count for FETCH FIRST 1 ROW ONLY. All invalid LIMIT, negative
row counts, schema errors and resource checks remain. The old
unsupported error expectation failed after slice 903 added FETCH.
The corrected Rust test passed along with all
37 observations per WAL mode against PostgreSQL 18.7. This checks pagination rather
than every plan shape.

Run in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && RUST_MIN_STACK=8388608 cargo test pagination_preserves && cargo build --bin squeal && python3 tests/fetch_ties.py && make lint
```
