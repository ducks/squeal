# ACL item descriptors

Register aclitemin as a stable scalar input routine with the pinned OID.
The existing type descriptor now supplies the physical layout used by
pg_attribute for CTAS columns. The related array is a catalog identity.
General ACL array input and quoted role names remain unsupported.

Ran `cargo build --bin squeal && python3 tests/aclitem_input.py && python3 tests/type_discovery.py && python3 tests/type_sanity.py && python3 tests/type_metadata.py && make lint`.
All 16 ACL checks and 79 catalog checks matched PostgreSQL. Discovery
covered 183 type identities. The isolated pg_regress pair test_setup
and type_sanity matched. Full-schedule qualification is tracked separately.
