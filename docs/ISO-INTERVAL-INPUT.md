# ISO interval input (455)

The interval parser handles compact and extended ISO groups, designators,
fractional fields and exponents. It checks intermediate calendar fields and
elapsed microseconds before combining years and months. Ordinary hour,
minute and second fields keep whole units exact and scale the fractional
part independently. For unsigned input with a decimal before a clock,
the decimal ends the day token.

Run with PostgreSQL 18.7 prepared in the project Nix shell.

```sh
cargo build --bin squeal
python3 tests/iso_interval_input.py
python3 tests/interval_fields.py
python3 tests/interval_qualifiers.py
make lint
```

All 98 ISO and precision comparisons, 76 field comparisons and 96 qualifier
comparisons matched PostgreSQL. Strict lint passed with Rust 1.86 and 1.99.1.
The unchanged interval run first differed at make_interval. The file still
fails. This coverage does not establish every historical input spelling or
arbitrary precision for ordinary fractional calendar units.
