# Grouped merge joins and distinct counts

Slice 1015 sorts row positions from two integer equality inputs when hash joins
are discouraged. The join saves the start of each matching inner run and
restores it on repeated outer keys. A per-group sort orders joined pairs
by the first distinct key before the aggregate transitions. The same plan
supplies EXPLAIN. Eleven PostgreSQL comparisons passed including duplicate
groups, NULLs, a low work_mem setting and EXPLAIN. This path supports direct
integer keys and grouped counts. It uses memory and retains the existing
candidate and byte limits. It does not implement disk spill.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/merge_counts.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
