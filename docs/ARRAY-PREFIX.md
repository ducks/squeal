# Bound ordered array state by slice endpoints

Slice 1014 retains only a stable sorted prefix after each batch for direct
ordered array slices ending at a positive constant of at most 5,000.
Unbounded and dynamic slices retain the ordinary array limit. Unsliced
aggregates get separate state. Six observations matched PostgreSQL,
including two slices over one order key, an unsliced reference, NULLs
and a 12,001-row source.

Validation included the temporary table compression argument from
slice 1067 to compile base 9a3cd6e1. In standalone diagnostic
pair-pcIiLH, both aggregate queries in tuplesort matched. The remaining
differences concerned CLUSTER ties and the final merge plan.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/array_prefix.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
