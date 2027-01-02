# Large heap copies in CTAS

Slice 1018 streams unfiltered, unmodified, storage-order rows from a large heap
into CREATE TABLE AS. The usual CTAS row, byte and storage validation
still runs before publishing any data. Ten PostgreSQL comparisons passed
including 11,002 source rows, temporary destinations, aliases, NULLs and
WITH NO DATA. Set operations, joins and reordered expressions retain
their existing execution paths.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/heap_copy.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
