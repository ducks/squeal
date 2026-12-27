# HAVING

The planner shares aggregate output slots across SELECT, HAVING and
ORDER BY. Grouping validation checks the predicate against input columns
and grouping keys, including primary key dependencies. A projected alias
is unavailable in HAVING. Only a true predicate retains a group.

~~~sql
SELECT kind FROM events GROUP BY kind HAVING count(*) > 2 ORDER BY kind;
SELECT 1 FROM events WHERE false HAVING true;
SELECT count(*) FROM events WHERE false HAVING count(*) = 0;
~~~

The second query returns one row without scanning events. With no
grouping keys, HAVING acts on a single implicit group. If there are no
aggregates, its value is independent of the input rows. The third query
counts the filtered input and returns zero.

The upstream scan guard uses integer division. Integer operands yield
the wider integer type, truncate toward zero and propagate NULL.
Division by zero raises 22012. A quotient outside the result type raises
22003.

The existing aggregate set and grouping limits still apply. Aggregate
comparisons support AND, OR, NOT and IS tests. Arbitrary expressions over
aggregate results, grouping sets and grouped stored views remain outside
this slice.

## Verification

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/group_by.py
python3 tests/sum.py
~~~

For the upstream check, start a fresh Squeal server and set PORT to its
listening port. Run from the repository root with a fresh output directory.

~~~sh
prefix=$PWD/.cache/reference/install
LC_ALL=C PGTZ=UTC TZ=UTC "$prefix/lib/postgresql/pgxs/src/test/regress/pg_regress" \
  --use-existing --inputdir="$PWD/.cache/postgresql-18.7/src/test/regress" \
  --outputdir="$(mktemp -d)" --bindir="$prefix/bin" --host=127.0.0.1 \
  --port="$PORT" --user=tester --dbname=postgres select_having
~~~

The unchanged regression matched the expected file including both
ungrouped column diagnostics and the final scan guard.
