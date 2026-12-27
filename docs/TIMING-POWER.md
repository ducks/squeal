# Timing arithmetic

The authenticated timing request caps elapsed milliseconds with
`LEAST(t.msecs::bigint + x.msecs, 2^31 - 1)`. The power operator
binds more tightly than multiplication and less tightly than unary signs
and casts. Repeated powers associate left to right. Integer operands
use double precision. Subtraction in this slice needs a double precision
operand. Numeric powers and general floating point arithmetic remain open.

With PostgreSQL 18.7, `make test-sql` matched 2,086 differential statements,
including the cap, NULL, negative exponents, NaN, infinity, domain errors,
overflow and underflow. `make lint test` passed.
