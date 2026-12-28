# Ordered lag windows

The one-argument form of lag takes a column and orders by one projected
or hidden column, with ASC or DESC and optional NULLS FIRST or LAST. The
first result is NULL. Each subsequent result receives the preceding
argument, including NULLs. The final ORDER BY and pagination happen after
the shift. Additional arguments, expressions as arguments, multiple windows,
frames, partitions, grouping, views and UNION remain unsupported.

Run the validation commands in spec 151 inside nix-shell. The PostgreSQL
18.7 differential matched 22 observations, including prepared calls,
timestamp comparisons and WITH over derived integer series of 8,919 and
10,000 rows. A separate check on each engine verified that lag of a volatile
column exactly matched the preceding generated value. Squeal rejected
10,001 input rows. Related checks matched 26 row_number, 26 crosstab,
52 derived table and 22 recursive query observations.

Use the standalone pg_regress command in PSQL-CROSSTAB.md with psql_crosstab
and uuid in separate fresh databases. On the isolated branch from 6fc9f6a
the unchanged crosstab regression passed. The UUID window statement parsed
and reached the unsupported extract of the year from now(). The UUID file
still differs on this base, including UUID functions, indexing and ordered
array aggregation.
