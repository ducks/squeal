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

## Comparison and negation (433)

```sh
cargo build --bin squeal && python3 tests/interval_operators.py
python3 tests/interval_fields.py && make lint
```

All 65 operator-suite observations, 76 input observations and strict lint
passed. The comparison uses a 128-bit count with 30 days per month, so
one month compares equal to 720 hours. Negation preserves the three fields,
swaps infinities and rejects both component overflow and a finite result
that would collide with the infinity sentinel. The first remaining upstream
mismatch was floating-point multiplication. Interval btree support and
the full interval script remain open.
