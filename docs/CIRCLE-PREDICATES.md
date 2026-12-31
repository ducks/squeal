# Circle predicates and distances

The spatial operators compare centers and radii, independently of the
area comparisons used by ordinary equality. Tangent circles overlap.
Point containment uses the exact radius and circle containment uses the
geometric tolerance. Point and polygon distances stop at the boundary,
returning zero inside the circle.

Run from a Nix shell with the pinned reference build.

```sh
cargo build --bin squeal
python3 tests/circle_predicates.py
python3 tests/geometry_circles.py
make lint
```

The 35 predicate checks and 39 existing checks matched PostgreSQL 18.7.
They cover joins, nulls, tangency, NaN, overflow and both argument orders
for distances. A diagnostic run on a fresh server used pg_regress with
`--use-existing test_setup point lseg line box path polygon circle geometry`.
Run `pair-FujVWe` passed the first eight files and matched the circle
comparison section of geometry. Its full geometry diff still contained
3,994 added or removed lines, down from 4,440 in milestone 586.
Circle transformations and GiST plans remain gaps. Polygon distances
require finite vertices. No additional whole file qualifies here.
