# Parallel worker limits

Slice 1007 tracks max_parallel_workers across SET, SET LOCAL,
transaction end and RESET. Execution clamps parallel group, distinct
and index cleanup workers independently from planning. Concurrent
statements do not yet share a process-wide allocator.

Lint and 13 new settings comparisons passed. 20 existing DISTINCT
checks and 53 parallel maintenance checks per storage layout matched
PostgreSQL. The PostgreSQL 18.7 baseline for tuplesort passed alone
in pair-reference-j8DsBk. Squeal's pre-change standalone diagnostic
pair-d3ISGT still included generation, clustering and ordering gaps.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/worker_cap.py
python3 tests/parallel_distinct.py
python3 tests/vacuum_parallel.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
