# Integer arithmetic in int2.sql

Integer subtraction and multiplication use the wider operand type. Two
smallint operands produce a smallint, so multiplying 32767 by a smallint
2 fails with SQLSTATE 22003. An integer 2 widens the result to 65534.
The signed minimum also fails when negated by multiplication or passed to
abs. Strict NULLs propagate. Absolute value supports signed integer,
floating-point and finite numeric arguments.

Left and right shift counts use integer values. PostgreSQL promotes a
smallint to a signed 32-bit integer before shifting and narrows the result
back to smallint. Shifts retain the left operand type.

## Verification

Build the server and run `python3 tests/integer_arithmetic.py` and
`python3 tests/numeric_product.py` in the Nix shell. The checks cover
result types and bytes, overflow messages, mixed widths, parameter inference,
binary protocol, NULLs, prior rows on late failure and filtered execution.

Run pg_regress against a database populated from the INT2_TBL statements
in PostgreSQL 18.7 test_setup.sql. The arithmetic cases in this slice
match the original int2.out. The full fixture also requires remainder,
column alias diagnostics and typed VALUES inputs from separate changes.
