# Integer formatting

The int4 overload of to_char supports runs of 9 with optional V or v
scaling. A short field produces hash marks. Multiplier and product
overflow produce SQLSTATE 22003. Other numeric masks and int8 formatting
remain unsupported.

Run `python3 tests/integer_format.py` after building the server to compare
80 observations against PostgreSQL, including NULLs and the empty mask.
