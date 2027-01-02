# Posting sort memory

CREATE INDEX uses maintenance_work_mem to choose an adaptive buffered
sort or an in-place sort for GIN and hash postings. The buffered path
requires room for a full scratch vector under both the session setting
and remaining posting allowance. Both paths order by key then row
slot. Replay and incremental appends use the in-place sort.

The setting defaults to 64 MB and accepts whole kB, MB and GB values
down to 64 kB. Fractional units, disk spill, and tuning other maintenance
operations are outside this slice.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/index_sort_memory.py
python3 tests/bitmap_ops.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Lint passed. Both WAL layouts matched 26 posting sort checks and
74 bitmap checks against PostgreSQL 18.7. The 10,000-row hash
builds exercise both 64 kB and default scratch limits.
