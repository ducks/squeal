# CLUSTER tie ordering

Slice 1016 uses the B-tree key comparator without the index position tie breaker
for CLUSTER under disabled index scans. This path sorts original positions
with the existing partition sort. Index scans and index builds keep their
position tie breaker. The scan choice remains a setting heuristic and
does not estimate heap versus index costs. Ten differential observations
and eleven temporary cluster observations matched PostgreSQL.

Validation included the temporary table compression argument from 1067
for base 9a3cd6e1. Diagnostic pair-cYc7jI matched all four CLUSTER blocks
in tuplesort including both ends of the heap after sorting duplicates and
NULLs. This branch still lacked the aggregate and merge plan changes.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/cluster_ties.py
python3 tests/temp_cluster.py
make lint
```

These checks cover a subset of tuplesort behavior. The full upstream
file remains unqualified.
