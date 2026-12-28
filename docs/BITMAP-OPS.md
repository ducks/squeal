# Two-index bitmap scans

When direct index scans are disabled and bitmap scans are enabled, two
simple predicates on ordinary integer B-trees can feed BitmapAnd or
BitmapOr. Scans use half-open bounds over stored row permutations. An OR
can use the same index twice and still emit overlapping matches once.
More complex expressions retain the prior access path and filter rules.

The executor divides work_mem between the two masks. Each logical page
covers 64 consecutive row positions. A bitmap keeps sparse exact page
masks until it reaches its entry budget, then records whole candidate
pages. The heap scan rechecks the original expression whenever either
operand was lossy. This model uses Squeal row positions and does not
simulate PostgreSQL heap file layouts. Integral kB, MB and GB work_mem
values are supported for these operators. Other operators retain their
existing budgets.

VACUUM and VACUUM (FREEZE) compact live rows. Squeal already removes
deleted tuples eagerly and stores immutable snapshots. Compaction marks
an unpinned snapshot safe for COUNT(*) to skip fetching exact matches.
Recovery and subsequent writes clear that proof. Explicit
autovacuum_enabled=false is persisted in pg_class.reloptions. There is
no background vacuum worker.

Tables can hold up to 100,000 rows within a 32 MiB table payload and 64 MiB shared catalog budget.
A full-width, type-compatible projection over one integer series can
feed INSERT directly. Values still pass through trigger, constraint and
index maintenance. COUNT(*) can consume the larger table. General joins,
ordinary result scans, COPY input and key sets retain existing limits.

## Verification

An isolated original pg_regress run against PostgreSQL 18.7 inputs passed
bitmapops.sql unchanged. The 70,000-row test returned 23 before and after
VACUUM and 2,485 for the union. The additional test
`python3 tests/bitmap_ops.py` compares counts and plan output with the
pinned server across both WAL layouts, including restart and rollback.
