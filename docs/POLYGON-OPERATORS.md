# Polygon operators

The engine supports polygon construction from circles, box construction
from points, relative position tests on polygon and box bounds, overlap,
containment, geometric equality and distance to a point. Polygon containment
checks intervals between boundary crossings for concave shapes.

Run `make lint test` and `cargo build --bin squeal && python3 tests/polygon_operators.py`
in the project Nix shell. The differential test covers construction,
NULLs, reversed vertex order, concave boundaries, distances, errors and
all twelve region predicates over generated shapes against PostgreSQL 18.7.

Nonfinite polygon predicates are unsupported. The cross product of polygon
vertex counts is bounded at one million for shape comparisons. Floating-point
boundary and distance rounding may differ near degeneracies. SP-GiST,
ordered windows and temporary query result tables have separate coverage.
