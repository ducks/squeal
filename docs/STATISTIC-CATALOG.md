# Column statistic slots

The pg_statistic catalog projects five slots from the same typed fields
used by pg_stats. Each kind takes the first free slot. Updating an existing
kind keeps its position. Imports persist slot order and the catalog checks
operator and collation identities using the pinned built-ins.

```sh
TMPDIR=/tmp nix-shell --run 'cargo build --bin squeal && bash /tmp/sqstats.sh target/debug/squeal'
TMPDIR=/tmp nix-shell --run 'python3 tests/statistic_catalog.py && python3 tests/attribute_stats.py && make lint'
```

All 41 physical catalog observations and 40 pg_stats observations matched
PostgreSQL 18.7 for both WAL layouts. The checks include updates in different
orders, inherited rows, range bounds, array values, clears and restart.
The paired run of test_setup and stats_import matched through the first
1,277 lines of stats_import. It still had 170 differing lines.

This catalog reflects Squeal's stored statistics. It cannot reproduce
all PostgreSQL ANALYZE sampling or user-defined comparison operators.
The direct index and lateral import paths remain separate work.
