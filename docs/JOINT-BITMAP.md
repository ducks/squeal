# Joint statistics for bitmap unions

Slice 999 selects separate composite B-tree probes for disjuncts
using two-column ANALYZE frequency estimates. Both shared conjuncts
remain heap filters, and execution rechecks the entire expression.
This path covers two integer alternatives and two shared equalities.
Unlisted pairs in a truncated MCV list use a singleton estimate.

14 new observations agreed with PostgreSQL. Partial bitmap and MCV
tests matched on another 11 and 17 checks. Lint passed. The wider
suite on 0703b674 reported 516 passes, six ignored and one range_walk
failure fixed separately in 967. Replaying create_index.sql lines
1455–1477 matched except for the independent parameterized join in 998.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/joint_bitmap.py
python3 tests/bitmap_input.py
python3 tests/mcv_statistics.py
make lint
RUST_MIN_STACK=8388608 make test
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
