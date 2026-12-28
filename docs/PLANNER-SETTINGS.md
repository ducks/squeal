# Scan preferences

Simple single-table queries and EXPLAIN (COSTS OFF) share a planner.
All four settings default to on. SET, SET LOCAL, SHOW and RESET use the
same transactional state as the other Boolean session settings.

* Disabling enable_seqscan lets usable index paths compete even on small
  analyzed tables. A required sequential scan shows Disabled in EXPLAIN.
* Disabling enable_indexscan removes regular and index-only scans.
  An eligible predicate can then use a bitmap scan.
* Disabling enable_indexonlyscan makes the integer primary path read the
  underlying rows even when the key alone would suffice.
* Disabling enable_bitmapscan removes bitmap candidates. This matters
  when regular index scans are also disabled.

A bitmap scan sets one bit per candidate position, walks those positions
in physical order and rechecks the index conditions. Sorting is separate.
The row limit bounds the bitset. The planner still uses a small-table
heuristic. It does not estimate page costs, combine multiple bitmaps or
prefer bitmaps over enabled direct scans.

The integer range walker now shares half-open bounds with single-column
unique enum indexes. It retains an ordered permutation per immutable
snapshot for one enum column and compares full enum order keys. Hash
indexes persist enum buckets by type identity and ordinal. Labels inserted
between existing labels may share a bucket, so equality is always rechecked.
Only integer primary keys currently support covering scans. Aggregate and
multi-table queries continue through the general executor.

## Verification

`python3 tests/planner_settings.py` compares 147 observations per WAL
layout against PostgreSQL 18.7, including restart, transaction rollback,
disabled fallback, reverse scans, bitmap rechecks, a multiword bitmap,
enum insertion and hash collisions.

The isolated, unchanged pg_regress enum test now matches through the
index section. Its first diff starts at expected line 427 for CREATE DOMAIN.
The file still fails overall.
