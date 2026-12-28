# Typed table alterations

The executor checks the resolved table descriptor before adding a column.
This covers parsing without an enum registry. The recovery check still
rejects a persisted descriptor mismatch.

cargo build --bin squeal and python3 tests/typed_tables.py passed including
the 42809 message on an empty relation. Unchanged typed_table passed in
focused pg_regress. Other typed-table alterations retain their existing limits.
