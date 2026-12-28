# Double precision math

Bind float8 math functions and the root operators. Degree functions reduce
angles before evaluation. The sign of each zero is retained through divisions
at poles. Gamma and error functions rely on the Linux math library. The
reentrant lgamma API keeps sign output local.

cargo build --bin squeal and python3 tests/float_math.py passed 20 paired
comparisons. make lint passed. Like the upstream script, special function
comparisons use extra_float_digits = -1 because erfc differed in the final
digit at default precision. This does not address high-precision numeric
overloads or non-Linux portability.
