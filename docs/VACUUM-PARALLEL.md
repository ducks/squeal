# Parallel index maintenance

Ordinary B-tree indexes on a single naturally ordered integer column
without nulls maintain one directory entry per distinct key. Range scans
seek entries and consume the corresponding slices of row positions. The
directory is shared across catalog snapshots and reconstructed on recovery.
Integer literal expressions use the existing expression evaluator and
store ordered row positions without a separate directory.

VACUUM checks index contents against immutable rows and compacts storage.
DELETE removes entries eagerly and can retain directory capacity for reuse.
The leader handles small indexes and at least one eligible index. Each
additional eligible index can use a worker, up to the requested PARALLEL
limit, max_parallel_maintenance_workers and eight worker threads per
operation. Zero workers requests serial cleanup. Errors prevent publication.
INDEX_CLEANUP ON is supported. Other explicit cleanup modes are unsupported.

## Sizes

pg_relation_size for a native table reports [modeled heap allocation](PLAIN-HEAP.md). For an
ordinary B-tree it reports allocated index bytes including row positions,
key directories and metadata. This differs from PostgreSQL heap and index
file sizes. The size threshold is configured in 8 KiB blocks or explicit
kB, MB or GB units. The settings are available through SHOW and
current_setting.

In a 10,000-row bulk build, PostgreSQL measured 90,112 bytes for the constant
index and 245,760 bytes for a regular integer index. Squeal measured 80,171
and 240,129 bytes respectively. Both place the constant index below 128 KiB.
After deleting all rows, vacuuming and refilling, PostgreSQL retained
147,456 and 466,944 bytes respectively. Squeal returned to the original
allocation. The recovery comparison uses 192 KiB to test the same split.

## Verification

The original PostgreSQL 18.7 vacuum_parallel.sql and bitmapops.sql passed
under isolated pg_regress runs. The differential test
`python3 tests/vacuum_parallel.py` exercises both WAL layouts, transactional
settings, serial and parallel cleanup, range scans and restart. A Rust
test checks the actual worker count before and after compaction.
