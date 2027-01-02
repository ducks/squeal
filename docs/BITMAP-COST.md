# Bitmap union cost estimates

Slice 1000 estimates heap coverage from ordered index endpoints and
compares sequential and bitmap work on analyzed tables. This model
charges tree descents, row work and heap accesses, but omits caching
and cross-column dependencies. Grouped array comparisons keep their
nested OR recheck in EXPLAIN.

11 new and 11 existing checks matched PostgreSQL. The partial bitmap
tests matched 34 observations per storage mode. Lint passed. With
tenk1 loaded and indexed, unchanged create_index.sql lines 1444–1454
matched create_index.out lines 3440–3470.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/bitmap_cost.py
python3 tests/bitmap_input.py
python3 tests/partial_bitmap.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
