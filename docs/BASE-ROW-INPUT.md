# Input validation for temporary records

A session catalog overlay supplies the current temporary column types
for input validation. When every field is a widget-layout base type,
the reader splits quoted fields, handles backslash and doubled quotes,
and distinguishes NULL from a quoted empty string. Invalid record
framing returns false. The element codec propagates its own errors.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/base_row_input.py
python3 tests/base_input_checks.py
make lint
```

PostgreSQL 18.7 matched 19 temporary row and 15 scalar and array
observations per WAL layout. The unchanged create_type replay now
matches through row validation. The first remaining difference is the
point containment function. General mixed-type record input remains open.
