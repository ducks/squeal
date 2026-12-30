# SQL standard interval style (450)

With IntervalStyle set to sql_standard, one leading minus applies to
the entire interval unless a later component carries its own sign.
Mixed signs or combined year-month and day-time values need explicit
signs on all three output groups. A style change affects presentation
and new text input. Existing scalar interval values keep their components.

Run in the project Nix shell with PostgreSQL 18.7 prepared.

```sh
cargo build --bin squeal && python3 tests/standard_intervals.py
make lint
```

All 31 comparisons matched PostgreSQL, covering the upstream style
transitions, mixed signs, fractional seconds, infinity, casts, assignment
and a read after RESET. The unchanged interval regression still differs
starting at the basic and extended ISO 8601 alternative formats. This
slice does not cover all ISO input forms or sub-microsecond rounding.
