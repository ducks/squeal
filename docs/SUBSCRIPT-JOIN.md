# Attribute joins with constant subscripts

An integer equality can narrow candidate rows when another conjunct compares
a plain column to an array column with a literal index. The join rechecks both
conditions. A missing element yields NULL. This preserves the existing row
budget even after adding bootstrap metadata to pg_attribute and pg_constraint.

Run `python3 tests/constraint_catalog.py` and `python3 tests/comma_equijoin.py`
after building the server. All 25 constraint checks and ten comma join checks
matched PostgreSQL. Lint and unit tests passed.
