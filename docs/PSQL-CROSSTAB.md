# Queries for psql crosstab views

PostgreSQL 18.7 psql handles the pivot and its diagnostics. Squeal supplies
typed query results, including CREATE TABLE AS VALUES, integer AVG, text
STRING_AGG with a constant delimiter, casts and FORMAT over aggregates,
finite date parts and abbreviated English month names.

VALUES supports up to 16 rows and resolves unknown literals against a
single concrete type per column. Ordered ROW_NUMBER supports one window,
one projected source column, direction and explicit NULL placement.
Partitions, frames and multiple keys remain unsupported.

Run the validation commands in spec 127 inside nix-shell. The focused suite
matched all 26 observations against PostgreSQL, alongside 26 ROW_NUMBER,
95 grouping, 52 derived table, 41 CTAS and 79 UNION observations.
Fourteen CTAS checks also survived restart.

For the unchanged regression, start a fresh Squeal server with database
regression and set PORT to its listening port.

~~~sh
cache=$(realpath .cache/core-reference)
input=$cache/postgresql-18.7/src/test/regress
regress=$cache/build/src/test/regress
LC_ALL=C TZ=UTC "$regress/pg_regress" \
  --bindir="$cache/install/bin" --inputdir="$input" --expecteddir="$input" \
  --outputdir="$(mktemp -d)" --dlpath="$regress" --host=127.0.0.1 \
  --port="$PORT" --user=squeal_regress --dbname=regression \
  --encoding=UTF8 --use-existing psql_crosstab
~~~

The standalone run passed. Both expected and actual output had SHA-256
`44039026efc4430898aaae7b35f4da5a72ac83bab67130dac9158b7b2dec4502`.
