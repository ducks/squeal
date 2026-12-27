# Plain VACUUM

DELETE already removes dead rows. VACUUM reclaims spare capacity in live
row vectors under the database lock. It skips buffers shared with snapshots
and leaves row order, serialized data, indexes and WAL unchanged. Use either
VACUUM or VACUUM followed by a single stored table name. Explicit transactions
are rejected. Options including ANALYZE, FULL and FREEZE are unsupported.

`nix-shell --run 'make lint test && cargo build --bin squeal && python3 tests/vacuum.py'`
passed unit checks including capacity and pinned snapshots and 14 PostgreSQL
observations. Duplicate-key diagnostics compare SQLSTATE only because Squeal
uses a shorter primary key error message.
