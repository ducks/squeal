# JOIN USING

SELECT supports inner and left joins on up to 32 matching-type columns.
Bare star lists keys in USING order followed by remaining left and right
columns. Qualified stars and references retain each input column, so an
unmatched right key stays NULL even when the unqualified key has a value.

The PostgreSQL 18.7 comparison in `tests/join_using.py` covers 15
observations including nested joins, duplicate matches, NULL keys,
column names and types, and errors for missing or ambiguous columns.
Stored view definitions and mutation sources with USING are unsupported.
