# Covering table constraints

CREATE TABLE and ALTER TABLE ADD bind table-level PRIMARY KEY, UNIQUE
and B-tree EXCLUDE with equality operators. INCLUDE columns can be
nullable and do not affect duplicate checks. The pg_constraint and
pg_index catalogs preserve key and attribute lists separately.
ALTER TABLE can adopt a compatible simple unique index under its own name.
Renaming during adoption, inherited keys, partial and expression index
adoption and deferred table-level constraints remain unsupported.

Run `cargo build --bin squeal && python3 tests/covering_constraints.py`
to compare 33 observations against PostgreSQL 18.7, including restart.
