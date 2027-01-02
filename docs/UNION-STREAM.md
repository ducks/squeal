# Streaming UNION ALL inputs

Slice 1013 forwards single-table identity projections in storage order through
the existing unordered UNION ALL visitor. A single ungrouped aggregate
over a derived union consumes rows up to the union input budget. Casts,
reordered fields and DISTINCT sets retain the general execution path.
Six observations matched PostgreSQL including a 12,000-row first or
second arm, a NULL row, outer filtering and OFFSET.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/union_stream.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
