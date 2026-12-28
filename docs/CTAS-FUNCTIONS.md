# Execute transactional table commands inside SQL functions and DO

One-statement table creation in volatile SQL functions must execute against the caller transaction and return a typed NULL.
Validate zero-argument SQL utility functions and execute top-level calls through the normal write path. Parse bounded literal dynamic CTAS commands and discard their results inside anonymous blocks.
Only direct top-level calls and literal table commands are supported. Nested expressions, switched roles and other utility statements are excluded.

Run `cargo build --bin squeal && python3 tests/ctas_functions.py` against PostgreSQL 18.7.
Compare 17 observations including rollback, restart, duplicate descriptors and no-data queries. Run the unchanged select_into script after test_setup.
