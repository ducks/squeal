# Point SP-GiST scans

Slice 1150 visits point partitions for spatial and NULL predicates, retains
NULL row positions and emits stored coordinates for index-only counts.
Bitmap scans evaluate the original predicate, preserving the argument
order of commuted containment rechecks. Open count scans include all
leaves. Ordered probes sort candidate coordinates by exact distance.
All 81 scan and plan observations and 23 existing maintenance and
restart observations matched PostgreSQL. Search uses the existing
balanced partition representation. The distance path sorts qualifying
entries in memory and does not prune by a nearest-neighbor bound.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/point_spgist_scans.py
python3 tests/point_spgist.py
make lint
```

These checks cover a subset of create_index_spgist behavior. The full upstream
file remains unqualified.
