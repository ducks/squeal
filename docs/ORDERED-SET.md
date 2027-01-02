# Ordered-set aggregates

Slice 1012 implements scalar percentile_disc and hypothetical rank over ascending
NULLS LAST keys. Discrete percentiles ignore NULLs, share one sorted
input across compatible fractions and honor aggregate filters. Rank
counts lexicographically preceding rows, including comparisons with NULL.
The implementation requires constant direct arguments. Descending and
custom NULL positioning, array fractions and disk sort remain out of
scope. All nine differential observations matched PostgreSQL including
the SQLSTATE for an invalid fraction.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/ordered_set.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
