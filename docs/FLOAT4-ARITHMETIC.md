# Floating point arithmetic

Addition, subtraction and division select real or double precision using the
multiplication type rules. Unknown strings take the type of the other operand.
Overflow and division underflow report 22003. Division by zero reports 22012
except for a NaN dividend. The prefix @ operator uses the existing absolute
value evaluator. float4send emits four network-order bytes.

Run `cargo build && python3 tests/float4_arithmetic.py` in nix-shell.
Ten comparisons check output types and rows for successes and SQLSTATE for
errors. Constant failures can follow RowDescription on Squeal when PostgreSQL
rejects them during planning. The standalone float4 script also requires
user-defined binary casts and named VALUES inputs.
