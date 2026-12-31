# Path and polygon distances

Path distance minimizes the checked segment distance over all edge pairs.
Closed paths include the edge joining the last point to the first. A single
vertex on an open path has no edges and gives NULL. A closed path with one
vertex has a zero-length edge. Polygon distance additionally considers the
filled interior so an enclosed polygon has distance zero even if the
boundaries never meet.

Run in the Nix shell using the pinned PostgreSQL 18.7 reference build.

```sh
cargo build --bin squeal
python3 tests/shape_distances.py
python3 tests/geometry_segments.py
python3 tests/path_operators.py
python3 tests/point_distances.py
python3 tests/polygon_operators.py
make lint
```

The 33 new observations and 245 existing observations matched PostgreSQL.
The native work-limit test rejected a product above one million edge pairs
with SQLSTATE 54000. Nonfinite polygon vertices remain unsupported.

Run `pair-SRPUmC` of the [geometry diagnostic](GEOMETRY-OPERATORS.md)
passed setup and all seven prerequisite shape files. All 1,365 output
lines from the Paths heading through the line before the Circles heading
matched the pinned output. Geometry as a whole still failed on this branch,
including line operators and GiST plans. These partial matches add no
qualified pass.
