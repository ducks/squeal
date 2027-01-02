# GiST point direction bounds

Operators for points to the left, right, below or above a constant
point admit half-plane searches. The packed tree uses the minima
and maxima of the corresponding coordinate to prune disjoint groups.
The original point comparison still decides equality and tolerance
at the boundary. Searches with nonconstant operands retain the
general expression path.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/point_direction.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The initial heap-scan variant matched 78 observations per WAL mode.
With index-only execution enabled both layouts matched 76 observations
including aliased keys, tolerance and restart.
Lint and 515 unit tests passed with six ignored.
