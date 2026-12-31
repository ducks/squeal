# Point distances and closest points

Point distance accepts a line, segment, box, path or polygon in either
operand order. A line projection intersects the line with a perpendicular
through the point. A segment first tries that intersection, snapping close
hits to an endpoint. A missed segment chooses the endpoint nearest the
perpendicular. Boxes minimize over the edges for outside points. Paths
include the closing edge only when closed. A point inside a polygon has
zero distance. The closest point operator returns NULL on NaN distance.

Run from the repository root in nix-shell.

```sh
cargo build --bin squeal
python3 tests/point_distances.py
python3 tests/polygon_operators.py
make lint
```

Use the same pinned [geometry command](GEOMETRY-OPERATORS.md) for setup,
seven shape files and geometry on a fresh in-memory server.

Run `pair-8W4A27` passed all eight prerequisites. The 797 output lines
following the first Distance to line heading and before the Lines heading
matched the pinned geometry output exactly. All 73 point projection checks
and 73 polygon observations matched PostgreSQL, including nonfinite point
cases and NaN containment in closed paths. Nonfinite polygon vertices
remain unsupported. The earlier multiplication join order difference and
later line and shape operators still prevent a complete geometry pass.
