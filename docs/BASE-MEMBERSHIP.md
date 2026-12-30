# IN with user-defined comparison operators

A base-type list binds the equality routine for IN and the inequality
routine for NOT IN. Each routine sees null operands according to its
strictness. A decisive true for IN or false for NOT IN ends the fold.
Otherwise a null comparison propagates. Both short and long lists use
the same linear scan. There is no hashed list optimization.

Ran `cargo fmt && cargo build --bin squeal && python3 tests/base_operators.py && python3 tests/expression_compat.py && python3 tests/operator_links.py && make lint`.
Both storage layouts matched 100 observations, including replacement,
rollback, nulls and lengths 1, 2, 8, 9 and 16. The 57 expression and
14 operator-link comparisons passed.
