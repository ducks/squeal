# Exact products of finite numerics

The search rank multiplies two decimal weights before applying the
floating-point rank. Numeric multiplication uses the significant digit
strings directly. The result retains both operands' combined display
scale, so 1.50 times 0.90 renders as 1.3500. A zero product keeps
this scale without a negative sign.

The 4,096-byte rendered limit applies to products, including the sign
and decimal point. Products too wide to fit fail with SQLSTATE 54000.
The maximum combined digit count of 4,097 bounds the work of direct
multiplication. Nonfinite inputs remain unsupported.

## Validation

The four focused unit tests passed, including carry propagation,
normalization, signed zero, large exact values and limits.

~~~sh
cargo test --bin squeal numeric::tests
~~~

The SQL binder is part of the topic ranking integration. Exercise that
build against PostgreSQL 18.7 with the commands below. The checks cover
category and state weights, modifiers, NULLs, random signed decimals,
small and large exponents, plus text and binary results.

~~~sh
cargo build --bin squeal
python3 tests/numeric_product.py
~~~
