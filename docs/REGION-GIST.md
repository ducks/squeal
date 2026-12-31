# Circle and polygon GiST scans

A packed GiST tree can use polygon bounds and conservative circle bounds.
The circle envelope includes the geometric tolerance and floating-point
rounding slack. The executor rechecks the original predicate against the
heap row. A small table that fits in a single leaf uses a sequential scan
when enabled, since a leaf without subtrees cannot prune any tuples.

Run in the Nix shell with the pinned PostgreSQL reference build.

```sh
cargo build --bin squeal
python3 tests/region_gist.py
python3 tests/gist_include.py
python3 tests/point_spgist.py
python3 tests/gist_exclusion.py
make lint
```

Each storage layout matched 108 observations across restart. The tests
compare forced index plans, small sequential plans, overlap and containment
queries with false positives, updates and deletes. The related checks
matched 20 covering, 23 point SP-GiST and 17 exclusion observations.
The [geometry diagnostic](GEOMETRY-OPERATORS.md) in run `pair-akBnqk`
passed all eight prerequisites and matched both index sections. Other
shape operations and equal-key ordering still differed on this branch.

New probes cover overlap and containment. They do not implement nearest
neighbor scans or covering circle and polygon indexes. Polygon bounds
require finite vertices.
