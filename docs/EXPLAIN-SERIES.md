# Integer series execution plans

Simple-query `EXPLAIN (COSTS OFF) SELECT` plans one to three integer
`generate_series` sources with constant arguments. EXPLAIN and execution
both build the physical plan from the bound SELECT. EXPLAIN does not
generate rows, so the query row limit applies only when the SELECT runs.

The planner pushes conjunctive inequalities and equality tests against
integer constants into the relevant scan. It orders inputs by estimated
cardinality, using one third for inequalities and one row for equality.
A three-way join can cache the product of the two smaller inputs and
reuse it for each row of the third. Column references retain their
original source slots across join reordering.

For DISTINCT on one ordered input, a sort covering every projected column
allows adjacent duplicate elimination. Otherwise the planner can use hash
grouping on up to 16 integer or pg_lsn columns. Sorting happens after hash
grouping. Each function input and each joined product is bounded by 10,000
rows. The existing query result memory budget still applies.

This is a bounded planning heuristic. PostgreSQL can choose different join
orders and grouping strategies. Other shapes continue through the general
executor. Unsupported EXPLAIN plans, costs, ANALYZE and extended-protocol
EXPLAIN remain outside this slice.

## Verification

Run `make lint test`, `cargo build --bin squeal`, `python3 tests/explain_series.py`,
`python3 tests/integer_series.py` and `python3 tests/pg_lsn.py`. The differential
probe matched PostgreSQL on 25 comparisons of plan lines, column metadata, tags and corresponding SELECT
rows.

For the standalone upstream check, run the pinned pg_regress against a
fresh Squeal server with a regression database. Set PG to the PostgreSQL
18.7 reference build root and PORT to the server port.

```sh
src="$PG/postgresql-18.7/src/test/regress"
"$PG/build/src/test/regress/pg_regress" --bindir="$PG/install/bin" \
    --inputdir="$src" --expecteddir="$src" --outputdir="$PWD" \
    --dlpath="$PG/build/src/test/regress" --host=127.0.0.1 --port="$PORT" \
    --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing pg_lsn
sha256sum "$src/expected/pg_lsn.out" results/pg_lsn.out
```

The unchanged pg_lsn regression passed. Expected and actual output both
had SHA-256 `3ab8311a37413bad4ea83b43cb626a941be813ec0df2912b98a946a107687398`.
