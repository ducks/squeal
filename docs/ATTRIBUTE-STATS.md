# Imported column statistics

Standalone SELECT calls to pg_restore_attribute_stats persist typed statistics
on table columns. Each column has separate local and inherited entries.
pg_clear_attribute_stats removes one entry. ANALYZE refreshes sampled local
columns, while a clear masks any older sample. The pg_stats view reports the
17 PostgreSQL fields, including value and frequency arrays and range bounds.

[Argument parsing](ATTRIBUTE-ARGS.md) validates types and required names.
Pairs update together. A malformed histogram or missing frequency array
returns false with a warning while other valid fields still update. Import
uses Squeal's typed array input and the existing transaction and savepoint
machinery. It does not replay SQL or call a reference server.

## Verification

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && make lint && cargo build --bin squeal && python3 tests/attribute_stats.py && python3 tests/restore_relation_stats.py && python3 tests/analyze.py && bash /tmp/sqstats.sh target/debug/squeal'
```

The comparison checks successful metadata, warnings, SQLSTATEs, partial
updates, inherited rows, rollback, clear and restart. The local driver runs
the pinned test_setup and stats_import SQL on a fresh server.

## Limits

Index statistics, lateral calls, reentrant domain checks and pg_statistic
slot projection are separate work. Imported statistics do not change query
plans. ANALYZE still collects a limited sample. The temporary schema label
uses pg_temp. No new complete regression file pass is claimed.

On this branch all 40 attribute and 46 relation observations per WAL layout,
26 ANALYZE checks and lint passed. The focused stats_import comparison
dropped from 765 to 194 differing lines. The attribute section through the
multirange examples matched, with differences starting again at domain DDL.
