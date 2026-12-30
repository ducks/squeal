# Temporal multirange columns

Date, timestamp and timestamp with time zone use the tagged canonical
multirange codec. Decoding checks component type, ordering and canonical
text. Existing empty and numeric encodings stay unchanged.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/multirange_storage.py && python3 tests/range_aggregates.py && make lint`.
The append and preallocated layouts each matched 219 PostgreSQL observations
including restart reads. All 233 range aggregate checks and lint passed.
The previous unsupported-DDL assertions now have positive differential
coverage for date columns and aggregate CTAS. These checks cover clean
restart, leaving crash and concurrent recovery outside this slice.
