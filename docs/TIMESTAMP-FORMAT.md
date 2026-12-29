# Timestamp format pictures

Slice 407 adds `to_char(timestamp, text)` for timestamps without time
zone. The formatter derives local calendar fields and time of day from
stored microseconds. ISO weeks use the week containing January 4 as
week one. Calendar years and ISO years each account for the lack of a
year zero when displayed.

Pictures can mix names, padded numbers, fractional seconds, Roman
months, ordinals and quoted text. Fill and translation modifiers apply
to one field. Translated names use the supported English locale.
Infinite timestamps and empty pictures produce SQL NULL. The input
picture and output text each have a one MiB limit.

The interval overload supports Roman months and literal text only.
It counts negative months back from December and handles complete
years even when the remaining month field is zero. Other interval
fields raise 0A000. Timestamp with time zone formatting and additional
date pictures are outside this slice.

## Evidence

The focused test runs the 13 original formatting statements from the
pinned PostgreSQL 18.7 `timestamp.sql` against both servers. It replays
the timestamp table setup, including four invalid inputs, and compares
the resulting 65 rows across 11 pictures. The fractional second and
Roman interval queries supply their own input. A second table of 22
timestamps checks BC dates, both finite bounds, leap years, ISO week
transitions and infinities. Additional
queries exercise variable pictures, precision, translated names, empty
pictures, special characters and NULLs. Comparisons include wire
metadata and exact padding.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt --check && cargo build --bin squeal && python3 tests/timestamp_format.py && python3 tests/number_format.py && python3 tests/time_extract.py && make check && git diff --check'
```

On top of `59623839`, all 113 setup and formatter observations matched,
including the invalid input SQLSTATEs. Squeal also rejected an unsupported
interval picture and an expanded result exceeding one MiB. The adjacent
suites matched 124 numeric picture checks and 55 time extraction checks.
The build reported the existing `fetch_update` deprecation in uuid.rs.
No whole-script pass is claimed by this focused test.
