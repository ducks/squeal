# Bounded comma joins

Run `cargo build --bin squeal && python3 tests/comma_equijoin.py` in
`nix-shell`. Ten observations matched PostgreSQL 18.7, including two
type_sanity catalog queries, duplicate matches, reversed operands and
NULL keys. Two 110-row tables exercise a product beyond 10,000 rows.

When the product of two plain tables exceeds the candidate limit, a
leading equality on integer or OID keys can use the existing inner join
probe. The executor checks the original WHERE condition on matches.
The candidate and byte limits still apply. If either key contains NULL
and there are additional predicates, the optimization is disabled so
the executor cannot suppress a required evaluation. Non-equality joins
and later equality predicates retain the original bound.
