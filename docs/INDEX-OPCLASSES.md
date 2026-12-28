# Explicit B-tree operator classes

An ordinary index key accepts an unqualified or pg_catalog-qualified class
before ASC, DESC and NULLS ordering. Binding checks the key type, including
the result type of supported expressions. An explicit default class uses
the same durable definition as an implicit one, including for unique keys.
The integer scan planner can use these ordinary indexes.

Under C collation, text_pattern_ops, varchar_pattern_ops and varchar_ops
use the existing byte order. The bpchar_ops comparator trims trailing ASCII
spaces from each operand before comparison. These four alternatives persist
on ordinary text and varchar columns. The engine validates their key types
on recovery and prints the class in pg_get_indexdef. Nondefault expression
and unique classes remain unsupported. Only integer probes use the current
index scan planner. Other ordinary indexes maintain physical row positions.

The built-in registry supplies pg_opclass and pg_opfamily entries for this
subset. It does not populate built-in pg_amop or pg_amproc rows. User-defined
B-tree classes, locale-dependent ordering and class options remain out of
scope.

## Verification

Run `python3 tests/index_opclasses.py` after building the server. The test
compares diagnostics, definitions and catalog rows with PostgreSQL 18.7,
restarts Squeal, writes another row and checks eight persisted permutations
against PostgreSQL ORDER BY. It also checks a descending range probe and
its EXPLAIN plan on 1,200 analyzed rows before and after restart.
For a mixed bpchar_ops key the reference orders
by rtrim of the text column followed by the descending integer key.

An isolated pg_regress run of unchanged btree_index.sql with the upstream
data directory matches the first 152 expected lines, including the four
initial index builds. The next difference involves a pg_proc row comparison
and its plan. The later int4_ops(foo=1) diagnostic matches. The file still
fails overall.
