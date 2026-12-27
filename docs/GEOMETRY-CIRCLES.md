# Circle measurements and comparisons

The circle overloads of `center`, `radius`, `diameter` and `area` read
the existing geometric scalar representation. Center returns a point.
The other three functions return double precision. Unknown arguments
to overloaded `center` and `area` need an explicit circle cast.

The six circle comparisons test area with PostgreSQL's absolute geometric
tolerance of 0.000001. Equal areas can have different centers. All six
comparisons return false if either area is NaN. This differs from
comparing the float8 outputs of two calls to `area`.

The distance operator `<->` computes the center distance minus the sum
of the radii. The result is zero for overlapping or touching circles.
The calculation scales the coordinate differences before squaring,
preserves NaN results and reports overflow or underflow as 22003.

The parser accepts the distance operator at generic operator precedence.
Other distance and measurement overloads, geometric indexes and binary
circle wire values remain outside this slice. Stored geometric values
continue to use the existing canonical text format.

## Verification

The unchanged PostgreSQL 18.7 circle regression passed against a fresh
Squeal listener. It covers input error positions and orders a self-join
by distance and the two areas. The focused test matched 39 PostgreSQL
observations, including NaN, infinities, tolerance boundaries, SQLSTATEs,
inferred circle parameters and both text and binary float8 results.
The existing line and geometric input tests matched 30 and 77 observations.

Run in the Nix shell with the pinned reference installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/geometry_circles.py
python3 tests/geometry_lines.py
python3 tests/discovery_geometry.py
~~~

For the focused upstream run, set `PORT` to a fresh Squeal listener's
loopback port and run the pinned driver from the project root.

~~~sh
root=$PWD
out=$(mktemp -d)
(
  cd "$out" || exit 1
  LC_ALL=C TZ=UTC PGTZ=UTC \
    "$root/.cache/reference/install/lib/postgresql/pgxs/src/test/regress/pg_regress" \
    --use-existing --inputdir="$root/.cache/postgresql-18.7/src/test/regress" \
    --bindir="$root/.cache/reference/install/bin" --host=127.0.0.1 \
    --port="$PORT" --user=tester --dbname=postgres circle
)
~~~
