# Numeric literals and grouped arithmetic

Binary, octal and hexadecimal SQL integer literals convert to decimal
magnitudes before signed type selection. Up to 4,096 characters may follow
the prefix, including separators. The existing numeric bounds still apply.

Integer conversion calls use the existing cast path. Aggregate addition and
subtraction reuse the scalar arithmetic binder. Bounded integer FOR loops
can emit notices with loop variable arguments and escaped percent signs.
Other argument expressions in these loop notices are unsupported.

Run `cargo build --bin squeal && python3 tests/numerology.py` for 43 paired
observations with PostgreSQL 18.7. Unchanged `pg_regress test_setup numerology`
passed with the setup tables supplying the integer and floating-point data.
