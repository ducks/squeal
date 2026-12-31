# Line segments and boxes

Segment equality keeps endpoint order. The less-than and greater-than
operators compare lengths with the geometric tolerance. The intersection
operator checks the crossing against both finite segments and snaps it to
a matching endpoint to avoid roundoff. Parallel segments have no unique
closest point. Segment distances still consider projections and endpoints.

For boxes, distance measures the separation of centers. Segment-to-box
distance checks containment and edge intersections before minimizing
distance to the four edges. Arithmetic transforms both corners, restoring
their order after complex multiplication and division.

Run from the repository root in the Nix shell with the pinned reference.

```sh
cargo build --bin squeal
python3 tests/geometry_segments.py
python3 tests/point_distances.py
make lint
```

The 69 segment and box checks compare successful column names, OIDs and
rows, plus error messages and SQLSTATEs. The 73 existing projection checks
cover points and shapes. Squeal can send RowDescription before constant
numeric errors where the PostgreSQL planner fails earlier. These tests
make no claim about matching that protocol phase.

Run `pair-pa3MQs` of the [geometry diagnostic](GEOMETRY-OPERATORS.md)
passed setup and the seven prerequisite shape files. The box section
matched exactly. The only differences in the segment section involved
line distance, intersection and containment, covered separately by
slice 596. The full geometry file still fails on this branch. Untyped
operands and nonfinite edge cases need further coverage.
