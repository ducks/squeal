# Line predicates, intersections and distances

Squeal compares lines using their coefficients and the existing checked
intersection arithmetic. Parallel lines, including coincident lines, have
no unique intersection point. Their distance uses the difference between
scaled offsets divided by the normal length. Perpendicular and axis tests
use the geometric tolerance.

Segment intersection accepts a crossing of the supporting line only if
the point lies on the finite segment. Nearby endpoints retain the original
coordinates. If a segment misses the line, the nearest endpoint sets the
distance. A parallel segment has no unique closest point. Line and box
intersection checks all four edges.

Run in the Nix shell with the pinned reference build.

```sh
cargo build --bin squeal
python3 tests/line_operations.py
python3 tests/point_distances.py
python3 tests/geometry_lines.py
make lint
```

All 81 focused observations matched PostgreSQL 18.7 including row metadata
and runtime overflow. Another constant overflow case matched SQLSTATE
22003 and the message but Squeal sent RowDescription before the error.
PostgreSQL failed earlier when planning the constant. That case remains
outside the match count. The existing 73 point projection and 30 geometric
constructor and line checks passed. Lint passed.

The pinned [geometry diagnostic](GEOMETRY-OPERATORS.md) in run
`pair-SfoQAu` passed test_setup and all seven shape files. Lines 1289–1771,
2062–2147, 2264–2286 and 2487–2494 of the expected geometry output matched
the corresponding line and mixed segment sections exactly. The first
remaining difference was the segment and point operator error at output
line 1779. Further shape operations and GiST plans remain incomplete.
The full geometry file failed and adds no upstream pass.
