# Sampling partition leaves

The scan input already contains storage relations only. EXPLAIN now
numbers all children from one, including the first leaf. The previous
extra skip suppressed a plan line even though execution sampled both rows.

Validation in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0

```sh
cargo fmt && cargo build --bin squeal
bash scripts/focused-sample.sh target/debug/squeal
python3 tests/partition_leaf_scan.py && make lint
```

Both unmodified PostgreSQL 18.7 files, test_setup and tablesample,
matched in a fresh database. Both WAL layouts matched 21 observations
including a nested partition and a restart. This focused run does not
establish the complete schedule result.
