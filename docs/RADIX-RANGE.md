# Text SP-GiST range and prefix scans

Slice 1019 supports bytewise text inequalities, pattern comparisons and the ^@
prefix operator. A prefix occupies one contiguous range in ordered key
storage. Index-only counts recheck stored text keys while bitmap scans
emit heap rows. The index accounts for allocated key storage. Fifty-one
focused observations and 76 existing SP-GiST text checks matched
PostgreSQL, including restart and EXPLAIN. This slice covers C-locale
text and leaves starts_with support for a separate change.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/radix_range.py
python3 tests/text_spgist.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
