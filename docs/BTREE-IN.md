# B-tree membership scans

An IN list of literal integers on the leading ordered key is sorted and
deduplicated for lookup. Binary searches locate disjoint slices of
matching positions. Nonleading conditions and oidvector predicates
use a sorted walk. All predicates are checked on each candidate.
Single-key DISTINCT over that same leading key can eliminate adjacent
duplicates while retaining either scan direction.

The index uses in-memory sorted positions. Page-level high keys and
truncated pivots are outside this representation. Nullable, negated or
nonconstant membership lists use existing general expression execution.

## Verification

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/btree_in.py
python3 tests/btree_ordered_scan.py
make lint
RUST_MIN_STACK=8388608 cargo test --bin squeal
```

Both WAL layouts matched 31 membership and 27 ordered comparison
observations. Lint and 514 unit tests passed with six ignored.
