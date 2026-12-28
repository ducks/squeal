# Retain aborted temporary heap allocations through VACUUM

Temporary writes can allocate tuple locations before a later row fails while preserving statement atomicity.
Retain only the aborted allocation tail, expose session-local page counts and release empty temporary heaps when truncation is enabled.
Permanent relations retain native storage accounting. Partial tail compaction is outside this slice.

Run `cargo build --bin squeal && python3 tests/vacuum_truncate.py` against PostgreSQL 18.7.
Compare 15 observations of failed writes and cleanup through reconnect. Unmodified reloptions passed pg_regress.
