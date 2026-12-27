# Time input

Spec 097 supports `time`, `time(p)` and `time without time zone` for p from
zero to six. Values keep the existing OID 1083 and canonical clock text
with zero-padded fields and trailing fractional zeros removed. Lexical order
then agrees with elapsed microseconds, including 24:00:00. Input rounds
fractional seconds to microseconds before applying column precision.
Precision changes on assignment and explicit casts leave comparisons at
the precision of their operands.

The accepted syntax covers numeric clocks, AM and PM, ISO date prefixes,
numeric offsets, default zone abbreviations and named zones. The offset is
discarded. Full zone names with varying historical offsets need a date.
Run `python3 scripts/time-zone-names.py` with the pinned PostgreSQL 18.7
reference installed to regenerate both lists under `data/timezone`.
The script compares all UTC offsets in each TZif file's 64-bit block and
adds the default abbreviation set. Runtime uses the embedded names and
does not consult the host timezone database.

This slice excludes time with time zone, relative inputs like now, free-form
calendar dates and precision above six. The input limit is 1024 bytes.

Run `cargo build --bin squeal`, `python3 tests/time_input.py` and
`python3 tests/discovery_clock.py` after building the reference. The former
compares all 30 statements in the pinned time.sql through pg_input_error_info,
then adds clock, zone and precision boundaries, typed comparisons and a
restart check. It compares rows, column metadata and error fields including
the statement position. The latter covers the existing time_in and interval
interfaces.

All 66 time statements, restart reads and 39 clock observations matched the
reference. On this branch alone, unchanged pg_regress output matches the
first 156 lines of time.out. The first difference is the diagnostic for time
addition, followed by the extraction queries covered separately.
