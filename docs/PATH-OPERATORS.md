# Path operators and polygon conversions

Path comparisons use vertex counts. Only two open paths concatenate.
Area returns NULL for open paths, and length includes the closure edge
only for closed paths. Point transformations preserve the delimiter and
use checked complex arithmetic. Closed paths and polygons can convert in
both directions. Boxes convert to four corners in order and polygons
convert to bounding boxes.

Run from the Nix shell with the pinned reference build.

```sh
cargo build --bin squeal
python3 tests/path_operators.py
make lint
```

All 30 checks matched PostgreSQL 18.7, including column metadata, division
by zero, overflow and the open-path cast error. The [geometry diagnostic](GEOMETRY-OPERATORS.md)
in run `pair-qAZfxw` passed setup and seven prerequisites. All path queries
except path-to-path distance matched. Polygon distance, other shape
operations and index plans still differ. Geometry remains unqualified.
