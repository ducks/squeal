# GiST distance order

A sorted point build uses a Morton key derived from interleaved ordered
single-precision coordinates. Full key values retain double precision.
A two-pass pairing heap visits bounding rectangles and tuples in
distance order, giving tuples priority at equal distance. Unrestricted
scans queue null distances last. Box restrictions on point keys reject
out-of-bounds leaves before they enter the queue.

The packed index keeps its own tree shape, node capacity and buffering
model. Ties may still appear in another order when page layout differs.
Use additional sort keys where SQL requires deterministic ties.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gist_distance_order.py
python3 tests/gist_nearest.py
python3 tests/spatial_null.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Initial comparisons exposed a difference in equal-distance order when
a null key was omitted from the queue. With nulls participating both
WAL modes matched 15 ordering, 43 nearest-neighbor and 48 null-key
observations.
Lint and 516 unit tests passed with six ignored.
