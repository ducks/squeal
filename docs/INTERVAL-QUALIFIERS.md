# Interval field ranges and precision (449)

Squeal retains the PostgreSQL field mask and fractional precision in result
and column type modifiers. Bare input uses the last field in the range.
Conversion retains larger units, truncates excluded smaller fields toward
zero and rounds fractional seconds separately.

Run in the project Nix shell with the pinned PostgreSQL 18.7 build available.

```sh
cargo build --bin squeal && python3 tests/interval_qualifiers.py
make lint
```

All 96 comparisons matched, including the upstream restricted-field block,
invalid input and overflow diagnostics, signed values, NULL metadata,
column assignment, casts and arithmetic. An unchanged pg_regress run of
test_setup and interval reached SQL-standard output before the first
difference. The interval file still fails. Precision above six is rejected
instead of warning and reducing precision. This check covers scalar uses
and makes no claim about interval arrays or recovery.
