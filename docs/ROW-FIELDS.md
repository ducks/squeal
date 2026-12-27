# Anonymous row field selection

A parenthesized ROW expression exposes fields named `f1`, `f2` and so
on in declaration order. The field name becomes the default label.
The selected expression keeps the field type and modifier even for NULL.

~~~sql
SELECT (ROW(1, 'x')).f1, (ROW(true, NULL::varchar(7))).f2;
SELECT (ROW(ROW(3, 'a,b'), 1)).f1, (ROW((ROW(1, 2)).f2, 3)).f1;
~~~

The second query returns a record and the integer 2. A record selected
from another row lacks a named composite descriptor. PostgreSQL 18.7
rejects `(ROW(ROW(1, 2))).f1.f2` with 42703. Squeal follows that rule.
Cast untyped strings and NULLs inside ROW before selecting them for
output. Converting an unknown field to text fails with XX000.

Binding requires a direct ROW constructor. Derived table record
descriptors, named composites and wildcard expansion are outside this
slice. Indirection chains are capped at 64 and the existing record size,
depth and width limits apply to the whole input row.

## Verification

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/row_fields.py
python3 tests/row_values.py
~~~

The field suite compares 28 observations across simple and extended
protocols, including prepared text and binary outputs, field metadata,
table rows, errors and cursor positions. It also exercises the native
indirection bound. The record suite compares 25 more observations.
