# Zoned age and Unix seconds

Run `cargo build --bin squeal && python3 tests/zoned_age_epoch.py && python3 tests/timestamp_age.py && python3 tests/zoned_parts.py && make lint`.

All 27 focused statements agreed with PostgreSQL 18.7, including 13 from
`timestamptz.sql`, leap-day borrowing, both orders across DST transitions,
NULLs, infinities and finite bounds. The adjacent suites passed 128 and 154
statements. Lint passed on both toolchains.

The comparison includes field metadata for successes and full error diagnostics.
For constant errors Squeal can send RowDescription before failing where the
reference fails during planning. The isolated test_setup and timestamptz run
still differed on constructors, zoned series, date arithmetic and local time
syntax. This slice claims no new full-file match.
