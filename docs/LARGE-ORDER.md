# Order single heaps by row position

Slice 1010 sorts row positions for direct projected columns, including queries with
a physical tuple order and scroll cursors. A compatible index can deliver
rows in order directly. Unordered filtered scans without pagination can
also stream under the table and byte limits. Unordered LIMIT scans and
join products keep their existing candidate limits. The new path uses
memory and does not implement a disk sort.

Fifteen focused observations matched PostgreSQL. The initial unit sweep
found a candidate budget failure in this change and an existing portal
snapshot failure on the base commit. Restricting unordered pagination
resolved the candidate failure. Snapshot accounting is tracked separately
in slice 1060.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/large_order.py
make lint
RUST_MIN_STACK=8388608 make test
RUST_MIN_STACK=8388608 cargo test --bin squeal read_perf_tests
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
