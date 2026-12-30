# Composite relation identity

The combined pg_class descriptor has a separate relnatts and reltype.
Constructing the row with the composite OID avoids a positional override
that overwrote relnatts for user composites.

Ran `cargo build --bin squeal && python3 tests/attribute_layout.py && python3 tests/type_sanity.py && make lint`.
59 catalog checks, 29 restart checks and 79 type checks matched PostgreSQL.
The unchanged type_sanity script still needs the ACL item layout.
