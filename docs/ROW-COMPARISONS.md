# SQL row constructor comparisons

Both ROW(a,b) and (a,b) use the existing row expression. Parentheses
around one expression preserve its scalar type. Each comparison resolves
its field operators independently, including coercion of untyped literals,
OID operands and prepared parameters.

Equality and inequality can reach a definite result after an earlier NULL
if a later field differs. Ordered comparisons stop at the first differing
field or NULL. IS DISTINCT FROM compares corresponding fields with null-safe
equality. The comparator skips later fields once the result is known.

The pg_proc predicates also need oidvector comparisons and sorting.
The comparison checks argument count first, then numeric values in order.
Decimal digit separators in SQL numeric literals are accepted between
digits, including the 1_000_000 namespace bound.

The 128-field record limit applies. Nested record fields, hstore fields,
row-valued IN lists and ordering or deduplicating an entire record as a
single value remain unsupported.

## PostgreSQL 18.7 verification

~~~sh
make lint test
cargo build --bin squeal
python3 tests/row_comparisons.py
python3 tests/row_values.py
python3 tests/row_fields.py
python3 tests/catalog_vectors.py
python3 tests/union.py
~~~

The comparisons suite matched 156 observations including simple and
extended protocol results, binary booleans, SQLSTATE, messages and cursor
positions. Existing row value, field and catalog vector tests matched
25, 28 and 106 observations respectively. The UNION suite matched 79.

The unchanged btree_index probe matches through expected line 155. Its
first difference is EXPLAIN for the pg_proc index-only scan. The first two
ordered row queries match PostgreSQL with the built-in abs overloads in pg_proc.
The next five row queries return the expected empty results. The isolated
probe also lacks the tenk1 setup table. No regression pass is claimed.

To repeat the isolated probe, start a fresh Squeal server with database
regression and --copy-from-dir set to the absolute data directory below.
Set PORT to its listening port.

~~~sh
cache=$(realpath .cache/core-reference)
input=$cache/postgresql-18.7/src/test/regress
regress=$cache/build/src/test/regress
LC_ALL=C TZ=UTC PG_ABS_SRCDIR="$input" "$regress/pg_regress" \
  --bindir="$cache/install/bin" --inputdir="$input" --expecteddir="$input" \
  --outputdir="$(mktemp -d)" --dlpath="$regress" --host=127.0.0.1 \
  --port="$PORT" --user=squeal_regress --dbname=regression \
  --encoding=UTF8 --use-existing btree_index
~~~
