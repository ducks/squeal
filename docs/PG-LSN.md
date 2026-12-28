# PostgreSQL log sequence numbers

The pg_lsn type accepts two hexadecimal words, each one to eight digits,
separated by a slash. Text output uses uppercase with no leading zeros.
The binary form is an eight-byte unsigned integer in network byte order.
Scalar and array type OIDs are 3220 and 3221.

LSN subtraction yields an exact numeric byte distance. Numeric offsets
round the resulting address to the nearest byte, with ties away from zero.
A negative or overflowing rounded address raises 22023. Numeric NaN is a
distinct stored value that sorts above finite values and raises 0A000 when
used as an LSN displacement. Infinite numeric values remain unsupported.

Run `python3 tests/pg_lsn.py` against the pinned PostgreSQL reference.
It covers the wire protocol, catalogs, input validation, arithmetic,
aggregates, integer concatenation and restart in both storage layouts.
The upstream regression also tests EXPLAIN output, outside this slice.

The [integer series planner](EXPLAIN-SERIES.md) subsequently added the
plan required by pg_lsn. The [full schedule](../evidence/milestones/105-upstream-series.json)
and isolated batches now match the unchanged file.
