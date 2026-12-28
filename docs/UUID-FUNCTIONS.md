# UUID generation, extraction and indexes

`uuidv7()` generates an RFC 9562 UUID for each invocation. An atomic
microsecond clock advances on repeated or backward clock readings.
The submillisecond fraction occupies the twelve bits below the version.
The remaining 62 variable bits use the same OS entropy source as
`gen_random_uuid()`. Ordering applies within one running server, before
any optional interval shift. Unshifted v7 generation also works in
stored column defaults.

`uuidv7(interval)` applies months and days in the session timezone before
elapsed microseconds. Infinite intervals and results outside the unsigned
48-bit Unix millisecond field raise SQLSTATE 22008. The interval syntax
and timezones available are those of the existing SQL engine. The finite
timestamptz range now extends from UTC year 1 through 11198. For future
Los Angeles timestamps beyond the timezone library's civil range, the
server uses the pinned zone's repeating transition rules by shifting
back three 400-year Gregorian cycles. The extended range covers the
entire v7 timestamp field.

`uuid_extract_version` checks the RFC variant. `uuid_extract_timestamp`
returns a timestamptz for versions 1 and 7, or NULL for other versions
and variants. Version 1 decodes 100 ns ticks from the Gregorian epoch
at microsecond precision. Version 7 reads only the 48-bit millisecond
field. Long English dates with a weekday, month, 12-hour time and GMT
offset accept the RFC test vectors.

The planner supports ordinary UUID B-tree range and ordering scans, and
hash equality scans with heap rechecks. Unique index conflicts identify
the index and key. EXPLAIN renders UUID literals and flattens chains of
the same boolean operator.

`python3 tests/uuid_functions.py` compares both WAL layouts against the
pinned PostgreSQL server. It checks 1,000 generated IDs for uniqueness,
order and variant, exercises every target year from 1970 through 10888,
and checks index probes and stored defaults after restart. The unchanged
PostgreSQL 18.7 uuid.sql regression passed in a fresh standalone database
with the ordered aggregate and LAG changes integrated.
