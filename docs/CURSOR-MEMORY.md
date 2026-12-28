# Pack cursor tuples in shared buffers and expose session memory contexts

Cursor allocation lifetimes and cache hierarchy must be observable through SQL.
Append values and offsets to two buffers shared across each cursor and charge capacities to cursor storage. Expose their spare space and session cache accounting through pg_backend_memory_contexts.
The view reports logical Squeal allocation contexts with conservative payload charges. Cache counts cover entries and inline storage and omit allocator overhead and prepared plan internals. Session rows require a direct simple-query scan.

Run `cargo build --bin squeal && python3 tests/cursor_memory.py` against PostgreSQL 18.7.
Compare 22 memory and lifecycle observations and 90 existing cursor checks with PostgreSQL.
