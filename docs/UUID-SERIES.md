# Generated series projections with defaults

Slice 1008 retains projected values from eligible generate_series
inputs, mapping them to destination columns in the specified order.
Omitted defaults are evaluated once per row at execution. This path
includes UUID columns, while partial field assignments and conflicting
inserts keep their previous handling.

Nine differential checks and lint passed. In run pair-UFNiki the
initial 20,001-row UUID load completed. Subsequent large reads still
exceeded the previous scan limit. The wider suite passed 516 checks
with one known failure on e301a016 in the snapshot budget test,
addressed separately in 1060.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/uuid_series.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
