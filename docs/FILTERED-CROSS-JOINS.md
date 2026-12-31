# Filtered cross joins

For a two-table product with a one-column numeric comparison or conjunction,
Squeal filters that input before choosing the smaller inner relation. The
original slot order is restored before evaluating projections. Constant
point subscripts are eligible. Volatile functions, comparisons across
inputs and potentially failing conversions use the ordinary scan path.
The unfiltered product must fit the existing candidate row limit.

Run in the Nix shell with the pinned PostgreSQL build.

```sh
cargo build --bin squeal
python3 tests/filtered_cross_joins.py
python3 tests/comma_equijoin.py
python3 tests/circle_predicates.py
python3 tests/geometry_circles.py
python3 tests/geometry_operators.py
make lint
```

The comparison covered 21 cross join observations, 11 existing comma join
checks and 181 geometry observations. Run `pair-hSEEd9` of the
[geometry diagnostic](GEOMETRY-OPERATORS.md) matched setup and the seven
shape files. The point arithmetic section matched, moving the first
difference to point-to-line distance. Geometry still failed.

PostgreSQL intentionally leaves the point table without statistics in
test_setup. Analyzed inputs can produce different nested-loop orders
under PostgreSQL's cost model. Tests compare unordered scan order in the
original setup and check ordered results after ANALYZE. Use ORDER BY
when row order is significant.
