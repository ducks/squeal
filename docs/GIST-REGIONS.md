# GiST region distances

A rectangle can be much closer to a target point than the actual circle
or polygon it bounds. Nearest-neighbor traversal uses conservative page
bounds and computes the true distance of each candidate from its heap
value before adding the leaf to the queue. Null distances remain last.
Circle center and radius projections, including floating radius
rounding, can use this ordered access path.

The supported target is a constant point. Scanning regions requires
the original shape in the heap. Other operator classes and arbitrary
expression keys are separate work.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gist_regions.py
python3 tests/gist_distance_order.py
python3 tests/point_regions.py
python3 tests/point_direction.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 24 region, 15 ordered point, 51 containment
and 76 directional observations.
Lint and 516 unit tests passed with six ignored.
