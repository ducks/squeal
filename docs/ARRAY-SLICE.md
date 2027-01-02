# One-dimensional array slices

Slice 1011 binds explicit lower and upper subscripts, clamps them to the array's
actual bounds, and renumbers the result from one. Ordered array aggregates
can feed this operation in the same SELECT. Eight differential observations
matched PostgreSQL including empty and NULL slices, negative lower bounds,
and ascending indexes into descending ordered data. Omitted endpoints and
multidimensional slices remain unsupported.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/array_slice.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
