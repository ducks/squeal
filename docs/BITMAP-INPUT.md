# Partial bitmap scans with a shared lookup key

Slice 997 builds a bitmap union when a partial index predicate is
equivalent to a disjunction arm and the other conjunct gives an index
range. The heap recheck retains both the predicate and range. This
does not infer arbitrary equivalences or handle more than two arms.

Lint passed, 11 differential checks and 34 existing checks in each
storage mode matched PostgreSQL. A local psql replay of unchanged
create_index.sql lines 1455–1468 matched create_index.out 3471–3495.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/bitmap_input.py
python3 tests/partial_bitmap.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
