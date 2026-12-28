# Rebuild simple unique indexes when table columns change

A dropped key or included attribute removes its dependent index and any UNIQUE constraint.
Rebase surviving positions, rebuild directories and refresh constraint identities in a staged catalog.
Keep foreign keys, expression indexes and partial predicates outside supported rewrites.

Run `cargo build --bin squeal && python3 tests/rewrite_unique.py` against PostgreSQL 18.7.
Compare 16 observations covering widening, removal, retained uniqueness and recovery.
