# Integer generate_series

In FROM, two or three integer arguments produce an int4 range or an int8
range when any argument is bigint. An alias supplies the column name
unless a column list overrides it. Each source materializes up to 10,000
rows. The surrounding query retains its ordinary join and output limits.

The PostgreSQL comparison in `tests/integer_series.py` covers 15 cases
and checks the local cap separately. Target-list calls, lateral references,
stored views and numeric or timestamp series remain unsupported.
