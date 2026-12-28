# Validate and retain heap and TOAST storage options

Storage parameters need stable ordering, typed diagnostics and independent namespaces.
Keep ordered options on the owning relation and reserve a durable overflow relation identity for explicit TOAST settings.
The server stores option metadata and continues to use its native row storage. Background workers and PostgreSQL TOAST page encoding are outside this slice.

Run `cargo build --bin squeal && python3 tests/heap_options.py` against PostgreSQL 18.7.
Compare 18 observations including option validation, reset and restart.
