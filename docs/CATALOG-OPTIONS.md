# Allow superuser repairs to public heap option arrays

Imported or stale catalog parameters may be unknown to current option validation.
Bind a pg_class filter normally and restrict raw replacement to reloptions on ordinary public heaps. Stage updates atomically and preserve unknown parameters for RESET.
Only constant array assignments under superuser context are supported. Other catalog columns and relation kinds remain protected.

Run `cargo build --bin squeal && python3 tests/catalog_options.py` against PostgreSQL 18.7.
Compare nine catalog observations through repair, recovery and RESET.
