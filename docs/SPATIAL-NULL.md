# GiST null positions

A point or box GiST stores null positions separately from bounded keys.
IS NULL scans the null positions and IS NOT NULL visits only bounded
entries. Unrestricted nearest scans retain nulls last. Covered rows use
the stored null marker without reading a heap column. Other projections
use the indexed heap positions. This does not add null-specific search
paths for other GiST operator classes or SP-GiST.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/spatial_null.py
python3 tests/gist_nearest.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 48 null and 43 nearest-neighbor observations.
Lint and 515 unit tests passed with six ignored.
