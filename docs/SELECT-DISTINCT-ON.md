# DISTINCT ON

The executor binds ordinal, alias and expression keys, validates the ORDER BY
prefix and includes missing group keys. Matching default-order btrees can
supply the grouping order. The executor sorts within presorted runs and
restores requested ordering after duplicate removal. One group key fixed by
integer equality can stop at the first ordered match. For index-only scans
of up to eight integer key columns, one lazy key cache belongs to the immutable
row snapshot and append invalidates it.

The optimized paths cover one table and identity subqueries. Other inputs
use a full sort. Grouping, ordered windows, unions and stored views with
DISTINCT ON are outside this subset. ORDER BY USING supports < and >.
The floor overload is double precision. Disabling enable_hashagg removes
the hash strategy from eligible series plans.

The focused suite compared 76 observations per WAL layout with PostgreSQL
18.7, including restart, rollback, NULL keys, errors and plans. Run the
validation commands in spec 140 inside nix-shell.

## Focused upstream probe

Start a fresh Squeal server with database regression, --copy-from-dir set to
the source data directory and --regress-module set to the absolute path of
the pinned regress.so. Set PORT to the listening port. The following uses the
unchanged setup script and one index definition from create_index.sql.

~~~sh
cache=$(realpath .cache/core-reference)
input=$cache/postgresql-18.7/src/test/regress
regress=$cache/build/src/test/regress
export LC_ALL=C TZ=UTC PG_ABS_SRCDIR="$input"
probe_distinct() {
  "$regress/pg_regress" --bindir="$cache/install/bin" --inputdir="$input" \
    --expecteddir="$input" --outputdir="$(mktemp -d)" --dlpath="$regress" \
    --host=127.0.0.1 --port="$PORT" --user=squeal_regress \
    --dbname=regression --encoding=UTF8 --use-existing "$1"
}
probe_distinct test_setup
grep '^CREATE INDEX tenk1_hundred ' "$input/sql/create_index.sql" |
  "$cache/install/bin/psql" -X -v ON_ERROR_STOP=1 -h 127.0.0.1 \
    -p "$PORT" -U squeal_regress -d regression
probe_distinct select_distinct_on
~~~

Both focused probes passed. The select_distinct_on expected and actual
output SHA-256 was
`b5254efae56908b5537674959ce2eb3dfe29a6207ce7557d5660cbbe9a023421`.
Schedule qualification remains blocked on the complete create_index
prerequisite.
