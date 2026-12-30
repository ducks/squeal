# External text and bytea storage

On ordinary heaps, SET STORAGE EXTERNAL records a column policy in
pg_attribute. New writes account for inline widths, 18-byte external
pointers and uncompressed overflow chunks on 8 KiB pages. Once a tuple
exceeds the activation threshold the allocator moves the largest eligible
values first until it meets toast_tuple_target. SET STORAGE DEFAULT
restores the type policy. Existing tuple locations and allocations survive
a policy change. DELETE keeps the allocated pages and TRUNCATE releases
them. The catalog persists these locations and the overflow allocation.

The allocation model controls tuple locations and pg_relation_size. Squeal
retains logical values in its native row store and snapshot format. This
does not implement PostgreSQL page files, compression, a queryable chunk
table, or PostgreSQL free-space reuse. The model tracks explicit external
columns and retains the existing approximation for default storage.
Alignment and placement on mixed, wide rows can differ from PostgreSQL.

Run `cargo build --bin squeal && python3 tests/external_storage.py && python3 tests/toast_catalog.py && make lint`.

All 75 storage comparisons and 29 adjacent catalog observations matched
PostgreSQL 18.7. They cover the pinned strings.sql blocks, a 20,000-byte
payload, delete, truncate, thresholds, rollback, and restart. Both Rust
lint runs passed. Other string expressions still differed in isolation.
