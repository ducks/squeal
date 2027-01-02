# Sample default statistics for integer column pairs

Omitting a statistics kind enables joint distinct counts, both
directed dependency strengths and the existing MCV list. ANALYZE
uses all rows of supported two-integer-column tables. Planner use
of the new summaries and expression statistics remain separate.

Both WAL layouts matched 9 live PostgreSQL observations. The two
multivariate unit tests passed with

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/default_statistics.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
