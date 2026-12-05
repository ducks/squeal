# Unary numeric signs

Slice 011b10 corrects the sign/cast precedence found during bytea qualification.
Postfix casts bind before unary signs:

```sql
SELECT -32768::int2;          -- 22003: the cast sees positive 32768
SELECT (-32768)::int2;        -- -32768: parentheses make the sign part of the operand
SELECT (-32768::int2)::bytea;  -- 22003, now matching PostgreSQL
```

Both signs now accept supported numeric expressions, columns and prepared
parameters. Unary minus performs checked integer negation for int2/int4/int8,
preserves NULLs and flips float8 signs, including signed zero and infinities.
Bare negative constants still retain their correct inferred integer type and
the int8 minimum remains representable. Parenthesized numeric constants follow
PostgreSQL's constant-sign folding rule.

An unknown unary-minus operand is ambiguous in PostgreSQL, so `-'1'`, `-NULL`
and an untyped `-$1` fail with 42725. Explicit casts or parameter OIDs resolve
the operand. Unary plus resolves an unknown operand to float8. Nonnumeric
operands fail with 42883 and the operator-position diagnostic.

The previously unscored bytea regression is now part of the exact SQL suite.
This does not implement numeric/decimal literals outside the supported int8
range, additional arithmetic operators, or PostgreSQL custom-plan constant
folding. In particular, existing Bind-versus-Execute constant-error timing
differences remain outside this parser fix.

## Validation

```sh
nix-shell --run 'make test-sql'
nix-shell --run 'make test lint test-extended-wire test-named-wire test-transactions'
```

Qualification passed: 1,175 exact SQL comparisons, including 45 new sign cases
and the previously unscored bytea case, plus 14 exact protocol comparisons for
inferred/fixed parameters and result metadata. The run also passed 115 Rust
tests, 15 Python tests, extended wire (23), named wire (18), transactions (7),
format checking and clippy. Differential cases cover casts on both sides of
parentheses, integer boundaries and overflow, float signs, NULLs, operator
errors and stored-column expressions. See
[recorded evidence](../evidence/milestones/011b10-unary-sign-precedence.json).
The whole upstream suite was not rerun; its score remains 2/235.
