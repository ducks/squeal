# Point arithmetic and shape centers

Point multiplication and division use complex arithmetic with checked float8
intermediates. Slope, inequality and horizontal or vertical tests follow the
geometric tolerance, including the vertical slope convention for coincident
points. Constant indices into columns can appear on the left of BETWEEN.
Point counts operate on paths and polygons. Polygon centers average the
vertices. Geometry text output uses the session's extra_float_digits setting
while internal coordinates retain their full precision.

Run from the repository root in nix-shell with the pinned reference build.

```sh
cargo build --bin squeal
python3 tests/geometry_operators.py
make lint
```

For a fresh in-memory server with the regression module and COPY paths,
run the pinned pg_regress with these arguments from a new scratch directory.

```sh
base=$repo/.cache/core-reference
src=$base/postgresql-18.7/src/test/regress
LC_ALL=C TZ=UTC "$base/build/src/test/regress/pg_regress" \
  --bindir="$base/install/bin" --inputdir="$src" --outputdir="$PWD" \
  --expecteddir="$src" --dlpath="$base/build/src/test/regress" \
  --host=127.0.0.1 --port="$port" --user=squeal_regress --dbname=regression \
  --encoding=UTF8 --use-existing test_setup point lseg line box path polygon circle geometry
```

The branch matched 92 differential observations, including division by zero,
underflow, overflow and four output precisions. Run `pair-j8m1Cf` passed setup
and all seven shape files. The first 434 lines of geometry matched exactly.
The filtered point multiplication produced the same rows in a different
order. The join uses stored table size before filtering. Point distances to
other shapes and further shape operations still differ. Geometry remains
excluded from the pass count.
