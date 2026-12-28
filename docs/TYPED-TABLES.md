# Typed tables

A public composite type carries an ordered descriptor of up to 128 scalar
fields. CREATE TABLE OF copies these fields into a permanent table, records
its type in pg_class.reloftype, and applies explicit defaults, nullability
and single-column primary or unique keys using the normal table machinery.
The descriptor and table association survive recovery. DROP TYPE checks
table and SQL signature dependencies before applying a cascade.

SQL functions may read fields from whole typed table arguments via $1.field.
Zero-argument SQL functions returning SETOF a named composite support a
direct SELECT * FROM scan of a table of that type. More complex set bodies,
nested composites, storing composites as columns and altering the composite
descriptor are outside this slice.

Run python3 tests/typed_tables.py after building squeal. It compares rows,
field types and errors against PostgreSQL and restarts Squeal to check the
stored descriptor and DROP TYPE restriction.
