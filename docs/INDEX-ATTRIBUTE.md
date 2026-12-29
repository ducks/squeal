# Expose index attributes, predicates and key operator classes

Index descriptions require column rows and key operator class IDs separate from payload metadata.
Build attributes from key and payload positions and derive default operator classes from PostgreSQL 18.7 catalog identities.
Unknown operator classes return NULL. Expression attributes and provider-specific storage types remain outside this slice.

Run `cargo build --bin squeal && python3 tests/index_attribute.py` against PostgreSQL 18.7.
Compare 23 attribute and operator class observations before and after restart.
