# Ordering by expressions outside the select list

A query can sort by a source expression without projecting it. A
grouped query checks those hidden sort expressions against its grouping
keys and functional dependencies. An ungrouped ORDER BY column raises
42803 with a cursor position.

~~~sql
SELECT count(*) FROM events GROUP BY id % 2 ORDER BY id % 2;
SELECT id FROM events ORDER BY upper(name), id;
~~~

Integer remainder has the same precedence as multiplication and
division. The result has the wider operand type. A nonzero remainder
has the sign of the dividend. A NULL operand yields NULL and a zero
divisor on non-NULL input raises 22012. Even the minimum bigint has
remainder zero when divided by negative one. Numeric remainder is
outside this slice.

The text overload of upper uses the pinned C locale. It converts ASCII
lowercase letters to uppercase and leaves other characters unchanged.

## Verification

The unchanged PostgreSQL 18.7 select_implicit regression passed.
The GROUP BY suite matched 95 observations, including prepared
parameters, expression precedence, NULLs, case conversion and cursor
positions for invalid sort expressions.

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/group_by.py
~~~

For the upstream check, set PORT to the port of a fresh Squeal server
and run from the repository root.

~~~sh
prefix=$PWD/.cache/reference/install
LC_ALL=C PGTZ=UTC TZ=UTC "$prefix/lib/postgresql/pgxs/src/test/regress/pg_regress" \
  --use-existing --inputdir="$PWD/.cache/postgresql-18.7/src/test/regress" \
  --outputdir="$(mktemp -d)" --bindir="$prefix/bin" --host=127.0.0.1 \
  --port="$PORT" --user=tester --dbname=postgres select_implicit
~~~
