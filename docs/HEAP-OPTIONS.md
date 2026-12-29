# Validate and retain heap and TOAST storage options

Storage parameters need stable ordering, typed diagnostics and independent namespaces.
The owning relation keeps ordered options. [Heap overflow catalog identities](TOAST-CATALOG.md) now follow schema eligibility.
The server stores option metadata and continues to use its native row storage. Background workers and PostgreSQL TOAST page encoding are outside this slice.

Run `cargo build --bin squeal && python3 tests/heap_options.py` against PostgreSQL 18.7.
Compare 18 observations including option validation, reset and restart.
