# Plain VACUUM

DELETE already removes dead rows. VACUUM reclaims spare capacity in live
row vectors under the database lock. It skips buffers shared with snapshots
and leaves row order, serialized data, indexes and WAL unchanged. Use either
VACUUM or VACUUM followed by a single stored table name. Explicit transactions
are rejected. FULL, FREEZE and parenthesized options are unsupported.

`nix-shell --run 'make lint test && cargo build --bin squeal && python3 tests/vacuum.py'`
passed unit checks including capacity and pinned snapshots and 14 PostgreSQL
observations. Duplicate-key diagnostics compare SQLSTATE only because Squeal
uses a shorter primary key error message.

## Statistics

VACUUM and ANALYZE refresh pg_class.reltuples for stored tables.
ANALYZE and VACUUM ANALYZE also measure each column's null fraction for
pg_stats. The engine's row limit fits the reference default sample, so
the scan includes every row. A subsequent write leaves the sample stale.
Empty input retains any earlier column sample. On ordinary stored tables
a rollback restores column samples while keeping the updated row estimate.
The estimate is copied only for matching relation identities.

This subset omits inherited and index statistics, histograms, distinct
estimates and planner cost changes. Only ordinary stored table estimates
are populated. Existing stores initially report -1 until maintenance runs.

`nix-shell --run 'cargo build --bin squeal && python3 tests/analyze.py && python3 tests/vacuum.py'`
matched 26 statistics observations, two restart queries and 14 maintenance
observations against PostgreSQL 18.7.
