# Computed EXISTS keys

Qualified outer columns and unambiguous bare references can be cast or
concatenated with literals before probing an EXISTS equality. Name keys
use the stored string value. An inner column prevents lifting that side.
Mixed inner and outer expressions on the same side remain unsupported.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/correlated_exists.py && python3 tests/correlated_where.py && make lint`.
All 15 EXISTS and 16 scalar checks matched PostgreSQL 18.7. Lint passed.
The type_sanity array-name query now executes. Missing catalog entries
still change its rows.
