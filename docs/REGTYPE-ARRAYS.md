# Native regtype arrays

Array elements use resolved type OIDs. Text input and output share scalar
name resolution. Binary elements use network-order u32. Array constructors
now locate failed casts at the offending element.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/regtype_arrays.py && make lint`.
All 11 PostgreSQL comparisons passed including stored values, ANY, ALL,
nulls and unknown names. The upstream exclusion predicate binds, but
tab_core_types still needs additional casts and temporal multirange storage.
These checks cover the text protocol. The prepared-statement view retains
its existing display representation.
