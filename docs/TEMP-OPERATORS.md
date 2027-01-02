# Session-local binary operators

Temporary operators are session-local and transactional. Qualified calls
can use integer subtraction. This does not provide arbitrary procedure
execution or expand the implicit operator search path.

`cargo fmt && cargo build --bin squeal && python3 tests/temp_operators.py && make lint`
matched 16 PostgreSQL observations on each WAL layout.
Lint passed.
