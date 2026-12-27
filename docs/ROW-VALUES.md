# Anonymous row values

The SQL row constructor evaluates each field with its own type and
modifier. The result has PostgreSQL type record, OID 2249, length -1
and wire modifier -1. An untyped string or NULL inside a record keeps
the unknown field OID 705 in binary output.

~~~sql
SELECT ROW(1, 'field', NULL::int8, ROW(true, 'x,y'));
SELECT ROW(NULL, 2) IS NULL, ROW(NULL, 2) IS NOT NULL;
~~~

The first expression produces a nested record. The second query returns
two false values because the row contains both null and non-null fields.
A row satisfies IS NULL when all its fields are null. IS NOT NULL
requires all fields to be non-null.

Each record carries an ordered list of field types and values.
`Record::field(position)` uses one-based positions. Missing positions
return None. A present NULL field has a type and a Value::Null.
`Record::len()` returns the field count. `Record::output()` returns
the text rendered with the evaluation settings of the statement.

Text output emits no characters for a NULL field and quotes empty
strings. Fields containing whitespace, commas, parentheses, double
quotes or backslashes are quoted. Double quotes and backslashes double
inside quoted fields. Binary output writes a field count followed by
each field's type OID, length and binary value. A NULL has length -1.

Records are transient. Each record allows up to 128 fields, nesting
through 16 levels and a 4 MiB retained size budget including rendered
text. Binary output has a separate 4 MiB cap and requires a supported
encoder for each field. Named composites, record input, anonymous
record storage and comparisons are outside this
slice. Direct constructors support [field selection](ROW-FIELDS.md).

## Verification

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/row_values.py
~~~

The differential suite compares 25 observations including prepared
parameters, nested records, binary descriptors, escaping, table rows,
NULL tests and an arithmetic error inside a field. A Rust test checks
field position boundaries and retained type modifiers.

After the COPY integration the debug server exhausted a worker stack
before rejecting a 17-level record. The binder and evaluator now dispatch
nested rows before entering scalar expression handling. The wire tests
accept depth 16, verify SQLSTATE 54000 at depth 17 and query the same
connection after rejection.
