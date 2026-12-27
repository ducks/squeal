# CREATE TABLE AS

A permanent CREATE TABLE AS derives column names, data types and type
modifiers from a SELECT. Optional column names replace projection labels
from the left. The target receives neither source constraints nor defaults.

~~~sql
CREATE TABLE snapshot (item) AS SELECT id, title FROM posts ORDER BY id;
CREATE TABLE blank AS SELECT * FROM snapshot WITH NO DATA;
~~~

The populated form reports SELECT and the row count. WITH NO DATA binds
the query, skips row evaluation and reports CREATE TABLE AS. Duplicate
columns, source errors and capacity failures leave no partial table.
Squeal checks the 10,000-row table limit and the existing 32 MiB catalog
budget before publishing the new relation. Normal transaction and
relation identity handling apply.

This slice covers SELECT sources, including joins, aggregates and UNION.
It supports simple queries and parameter-free extended protocol commands.
Temporary targets and IF NOT EXISTS are outside this slice.

## Verification

~~~sh
make lint test
cargo build --bin squeal
python3 tests/create_table_as.py
~~~

The focused test reads the original PostgreSQL 18.7 test_setup table
definitions and CTAS statements, then loads onek.data and tenk.data via
COPY FROM STDIN. It compares result column metadata, command tags, row
counts and SHA256 digests of all 11,000 DataRow payloads. Other probes
cover alias lists, ordering, UNION ALL, aggregates, no-data creation,
invalid casts, duplicate names, explicit commit and rollback.

All 41 observations matched PostgreSQL. After stopping and restarting
Squeal on the same data directory, 14 further comparisons confirmed
the persisted results and absence of failed or rolled-back tables.
This checks the setup copies independently of the rest of test_setup.
