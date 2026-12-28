# Boxes and ranked spatial plans

Area comparisons use geometric tolerance. Shape equality compares the
coordinates directly. SP-GiST can return box values from partition
bounds on single-column relations, including temporary tables. DROP INDEX
resolves the session namespace first unless explicitly qualified.

Merge full joins use all eligible conjunctive integer equalities as a
composite key and then check the original condition. This avoids generating
a quadratic intermediate when the first component has many ties. Inputs,
candidate pairs and results each have a 100,000-row limit. The result
byte limit remains in effect.

Run the following in the project Nix shell.

```sh
make lint test
cargo build --bin squeal
python3 tests/box_regression.py
python3 tests/geometry_circles.py
python3 tests/full_join_conditions.py
python3 tests/mixed_joins.py
```

The box and circle comparisons matched 23 and 39 PostgreSQL 18.7
observations respectively.
The two join tests matched 7 and 13 reference observations. Both unchanged
scripts passed individually in fresh native stores with the pinned
PostgreSQL 18.7 regression driver and no setup scripts. The local probe was
`PYTHONPATH=tests python3 /tmp/run-module.py box polygon`. Full schedule
qualification remains separate.
