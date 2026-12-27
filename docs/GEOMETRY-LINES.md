# Geometric constructors and line equality

Squeal accepts `point(float8, float8)`, `lseg(point, point)` and
`line(point, point)`. Segment endpoints retain their input order and may
coincide. A line requires distinct points. The constructor reports 22023
for duplicate points while the text input function reports 22P02. Bad
point, segment and line literals in INSERT now carry the input position.

The `=` operator on two lines and `line_eq(line, line)` test proportional
coefficients with PostgreSQL's absolute tolerance of 0.000001. If either
line contains NaN, all coefficients must match exactly under float8
equality. The engine evaluates this operation separately from ordinary
equality join keys because tolerance-based equality is not transitive.

Geometry retains its existing canonical text representation. Other
constructor overloads, geometric ordering, binary geometric wire formats
and general geometric indexing remain outside this slice.

## Verification

Both unchanged PostgreSQL 18.7 tests passed against a fresh Squeal
database. The focused differential suite matched 30 observations,
including parameter type inference, output metadata, case-specific
SQLSTATEs, overflow-free proportional comparisons, NaNs and infinities.
The existing geometric input suite matched 77 observations.

Run from the Nix shell with the pinned reference installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/geometry_lines.py
python3 tests/discovery_geometry.py
~~~

For the focused upstream run, start a fresh Squeal listener and set
`PORT` to its loopback port. Run the pinned driver in a temporary output
directory from the project root.

~~~sh
root=$PWD
out=$(mktemp -d)
(
  cd "$out" || exit 1
  LC_ALL=C TZ=UTC PGTZ=UTC \
    "$root/.cache/reference/install/lib/postgresql/pgxs/src/test/regress/pg_regress" \
    --use-existing --inputdir="$root/.cache/postgresql-18.7/src/test/regress" \
    --bindir="$root/.cache/reference/install/bin" --host=127.0.0.1 \
    --port="$PORT" --user=tester --dbname=postgres lseg line
)
~~~
