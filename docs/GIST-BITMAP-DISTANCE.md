# Point GiST bitmap scans

When ordered scans are disabled, a GiST point containment search
can walk intersecting leaf envelopes, record candidate heap slots
and recheck them in heap order. Sorting then computes the requested
distance independently. This preserves access to heap-only columns
and the ordinary sort's handling of tied distances.

The new path handles point-in-box searches. Its exact bitset costs
one bit per heap slot, rounded to whole words, and the existing table
row limit bounds allocation. Other GiST bitmap predicates remain
outside this slice.

PostgreSQL 18.7 matched 27 point order observations per WAL layout
including restart.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gist_distance_order.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```
Lint passed. With slice 875, 516 unit tests passed and six were ignored.
