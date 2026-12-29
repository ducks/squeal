# Timestamp calendar input

Slice 408 resolves timestamp without time zone against session date order and
transaction time. Zone names and displacements are checked before discarding
their offsets. Fractional seconds round to microseconds before column precision
is applied. Postgres display accepts YMD input order.

`TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/timestamp_input.py'`
matched 86 comparisons against PostgreSQL 18.7, including the literal inserts
from timestamp.sql, invalid zones, BC dates, and local transaction time.

The parser has a 4096-byte limit and a bounded set of calendar spellings.
Postgres DMY display, precision above six and the full timezone abbreviation
grammar remain outside this slice. This check alone gives no upstream file credit.
