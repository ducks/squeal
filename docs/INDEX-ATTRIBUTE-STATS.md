# Attribute statistics for expression indexes

ANALYZE computes the fraction of null keys, average width and distinct
count from matching rows of ordered expression indexes. It uses the
existing index projection and the C locale lower-case comparison. For
a large number of distinct keys relative to the row count, the estimate
is a negative fraction. Plain index attributes and INCLUDE columns do
not receive expression samples.

The index definition carries the statistics through recovery. Updates by
attribute name or index ordinal, partial updates, slot order and clearing
share the [column statistics catalog](STATISTIC-CATALOG.md). pg_stats
exposes the index name and expression column name. pg_statistic uses
the index OID and the index attribute number. Removing the index also
removes its stored statistics.

This slice covers fixed fields from a full scan. It does not generate
PostgreSQL's sampled histograms, common value lists or correlation during
ANALYZE. Width estimates cover fixed-size values and text. Other variable
length values have unknown width. Manual import can populate supported
slots. These comparisons do not claim a whole stats_import pass.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && python3 tests/index_attribute_stats.py && python3 tests/statistic_catalog.py && python3 tests/attribute_stats.py && python3 tests/index_statistics.py && python3 tests/routine_indexes.py && make lint'
```

PostgreSQL 18.7 matched 42 expression index observations including
recovery, 14 index statistics observations and 22 routine index
observations. The physical and logical column statistics checks matched
41 and 40 observations respectively per WAL layout. The physical
check initially hit a socket timeout during concurrent builds and
passed on retry with the same timeout. Lint passed.
