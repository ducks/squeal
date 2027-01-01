# COPY TO STDOUT

Simple queries support COPY of a table, an ordered column list or a
parenthesized SELECT. Table exports exclude inheritance descendants.
Direct view exports report PostgreSQL's hint to use a SELECT.

The wire response starts with CopyOutResponse. It sends a CopyData frame
for the optional header and one per record. CopyDone and the COPY count
follow successful rows. A late failure sends the error after earlier
records and omits CopyDone. Output is generated one record at a time
from the executor's materialized SELECT result. The existing 8 MiB
serialization limit applies per record and to complete scratch files.

Text format uses tab separators, backslash escaping and `\N` for SQL NULL.
CSV supports HEADER, FORCE_QUOTE, QUOTE and ESCAPE in modern and legacy
syntax. The named encoding or active client encoding applies after escaping.
File output shares the encoder and requires an authorized scratch path.

The export holds the existing catalog lock through the transfer. This
supports FOR UPDATE for direct column projections of a single table,
with coarser locking than PostgreSQL. Binary COPY is unsupported.

## Verification

After building the server, run `python3 tests/copy_stdout.py`,
`python3 tests/copy_export.py` and `python3 tests/copy_roundtrip.py` in the
Nix shell. PostgreSQL 18.7 matched 45 raw wire and psql comparisons,
32 file export checks and 15 encoding round-trip observations.
The unchanged copyselect.sql fixture still requires JOIN USING and
multi-command simple queries in separate changes.
