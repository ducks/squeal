# Column rewrites

Plain heap columns can widen from int2 to int4 or int8 and from int4 to
int8. Dropping a column drops any GiST index using that column, including
payload attributes. Surviving indexes rebuild with adjusted positions.

This bounded implementation compacts physical positions and does not
preserve tombstones in pg_attribute. It rejects tables with constraints,
defaults, inheritance, dependent views or other index families.

Run `cargo build --bin squeal && python3 tests/column_rewrite.py` for paired
PostgreSQL 18.7 checks before and after native restart.
