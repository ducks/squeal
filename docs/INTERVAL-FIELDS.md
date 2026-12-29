# PostgreSQL interval fields

## Input (429)

The parser keeps calendar months and days distinct from elapsed microseconds.
A bare number before a clock denotes days. Fractional years round to months
with ties to even. Fractional months use thirty days per month. The parser
also accepts signed year-month fields, larger calendar units and verbose
input with a leading @ or trailing ago. Input errors preserve the original
text and INSERT reports the literal position.

Run in the Nix shell with the pinned PostgreSQL 18.7 build.

```sh
cargo build --bin squeal
python3 tests/interval_fields.py
python3 tests/epoch_interval.py
make lint
```

All 76 field observations matched, including the opening upstream statements,
table contents, metadata, SQLSTATE, messages and error positions. The unchanged
interval script still fails at comparison predicates in this slice. Decimal
fields beyond six fractional digits and restricted field typmods remain gaps.

All 30 epoch and division comparisons and strict lint also passed.
