# Statistics for unique numeric expressions

ANALYZE uses the same checked key evaluation as uniqueness checks.
Rows outside a partial predicate do not enter the sample. The server
stores null fraction, width and distinct count, and exposes those fields
through pg_statistic and pg_stats. Concurrent rebuilds preserve them.

Both WAL layouts matched 18 PostgreSQL observations after analyze,
concurrent reindex and restart. The integer division and collated index
suites also matched 18 and 17 observations per layout respectively.
This covers numeric key expressions and direct integer text casts.
Histograms and correlated estimates remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/unique_analyze.py
python3 tests/division_index.py
python3 tests/collated_index.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
