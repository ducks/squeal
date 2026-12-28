# Exact decimal powers

Numeric exponents use bounded repeated squaring for nonnegative integers
through 4096, with zero and unit bases handled directly. General fractional,
negative and NaN powers are unsupported. Rounding uses the input scales
and magnitude of the result.

cargo build --bin squeal and python3 tests/numeric_powers.py matched four
PostgreSQL 18.7 checks. make lint passed. Unmodified float8.sql passed
pg_regress after running the FLOAT8_TBL section from test_setup.sql.
