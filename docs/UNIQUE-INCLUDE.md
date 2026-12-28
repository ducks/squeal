# Unique index payload columns

Unique index descriptors retain separate key and INCLUDE positions.
Only keys enforce uniqueness. Catalog definitions and indkey include the
payload attributes. The unique probe directory remains key-only. A
covering read plan and constraint-backed definitions are separate work.

Run `cargo build --bin squeal && python3 tests/unique_include.py` to compare
15 observations against PostgreSQL 18.7, including native restart.
