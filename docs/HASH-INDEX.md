# Hash indexes

A single integer, floating-point, text, varchar, name, enum or MAC address
column can use a hash index. Explicit built-in default operator classes
must match the key type. Partial membership is limited to equality of the
indexed integer column with an integer constant. A different constant
cannot use that index.

The durable postings retain duplicate keys and row positions. A derived
directory groups sorted hashes by their high bits. Fillfactor (10 through
100, default 75) sets the target occupancy of an 8 KiB bucket and thus the
number of buckets. ALTER INDEX SET changes that target and invalidates
the directory. REINDEX INDEX extracts the postings from the source rows.
Both operations currently target hash indexes. The executor rechecks
equality on every candidate, including bitmap scans. Signed float zeros
and NaN payloads map to canonical keys. Neither PostgreSQL hash page
layouts nor physical overflow page locking are modeled.

The regression also builds unique B-tree keys using abs(float8) and
int4 plus an int4 literal. The unique checker evaluates those expressions
and rejects integer overflow. DROP TABLE accepts CASCADE on tables
without external dependents. Existing dependency checks still apply.

Run `python3 tests/hash_indexes.py` after building the server. It compares
plans, results, index definitions and SQLSTATEs with PostgreSQL 18.7 under
both WAL layouts, including rollback and reopen. Duplicate-key wording
still differs. The unit test checks that two different strings reach the
same hash candidates and that changing the fillfactor resizes the directory.

The isolated upstream hash_index run on this branch differs by ten errors
for cursor commands, CHECKPOINT and TRUNCATE handled separately.

The full hash_index script passed in a fresh database on the combined
cursor, hash, checkpoint and truncate branch. The probe used
`pg_regress --use-existing hash_index` with the pinned regression data
directory exposed for COPY. Shared schedule credit is tracked separately.
