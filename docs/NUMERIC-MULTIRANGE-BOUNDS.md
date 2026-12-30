# Numeric multirange bounds (483)

A short exponent literal can expand to 131,072 integer digits per endpoint.
Numeric range and multirange input, normalized output and storage replay now
allow two full numeric inputs plus punctuation. Other subtypes retain their
64 KiB limit. Numeric multirange parsing charges each decoded component
against 8 MiB before sorting, including components a later merge can discard.
Excess expansion raises SQLSTATE 54000.

```sh
cargo build --bin squeal
python3 tests/numeric_multirange_bounds.py
python3 tests/multirange_storage.py
python3 tests/range_aggregates.py
cargo test multirange
make lint
```

All 14 observations per layout matched PostgreSQL 18.7, including the four
unchanged ANALYZE statements, expanded endpoint output, a text round trip
and reads after restart. Both layouts rejected excessive expansion.
The existing storage checks passed 212 comparisons per layout, the aggregate
suite passed 233 checks and three Rust tests passed. This leaves separate
gaps for custom types and their privileges. Older binaries with the 64 KiB
limit may reject large values stored by this version.
