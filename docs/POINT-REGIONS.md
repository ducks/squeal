# Point containment by indexed regions

Point GiST scans can prune circle and polygon membership candidates
with a region envelope. Exact point leaf bounds reject disjoint and
nonfinite coordinates before the full region predicate is evaluated.
The box-contains-point operator can commute to the indexed point key.
The original expression remains responsible for the final recheck.

The metadata and scan changes apply to ordinary point GiST keys.
SP-GiST and expression indexes remain outside this slice.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/point_regions.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

The initial heap-scan variant matched 53 observations per WAL mode.
With index-only execution enabled both layouts matched 51 observations
including plans and results after restart.
Lint and 515 unit tests passed with six ignored.
