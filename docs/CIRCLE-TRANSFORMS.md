# Circle transforms and conversions

Point addition and subtraction translate the center. Complex multiplication
and division transform the center and scale the radius by the point's
magnitude. Operations use checked intermediates. A circle converts to its
inscribed square or an approximating polygon. A box converts to its
circumscribed circle and a polygon uses the average vertex position and
average distance to that position.

Run in the Nix shell with the pinned reference build.

```sh
cargo build --bin squeal
python3 tests/circle_predicates.py
python3 tests/geometry_circles.py
python3 tests/geometry_operators.py
make lint
```

All 50 spatial checks, 39 original circle checks and 92 point checks
matched PostgreSQL 18.7, including output labels and numeric errors.
The [geometry diagnostic](GEOMETRY-OPERATORS.md) in run `pair-oSEgnX`
passed setup and the seven shape files. Geometry still differed by 3,056
added or removed lines. Remaining circle differences include join order,
ties in distance sorts and GiST index plans. No whole-file gain is claimed.
