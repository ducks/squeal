# Floating point VALUES

Choose float8 when one row declares it and the other values are compatible
integers, numeric or floating point. Coerce each expression before building
the UNION ALL plan. Other mixed types still require explicit casts.

cargo build --bin squeal and python3 tests/float_values.py matched four
PostgreSQL 18.7 queries. The error function, gamma and inverse tangent
queries in float8.sql now match the upstream output.
