# Ordered aggregates

COUNT(DISTINCT value) counts non-null keys per group. ARRAY_AGG keeps
nulls and accepts one ordering expression, direction and null placement.
Inputs support integers, UUIDs, text, dates, timestamps and booleans.
Other types and multiple ordering keys remain unsupported. Both operations
charge retained values to the grouping budget. Arrays stop at 10,000 elements.
Unordered aggregation follows the source scan and has no stable order guarantee.

After `cargo build`, `python3 tests/ordered_aggregates.py` matched ten
observations and `python3 tests/group_by.py` matched 95. `make lint test` passed.
