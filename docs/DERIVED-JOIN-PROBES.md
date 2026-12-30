# Joining a derived input

A leading derived table can now participate in the bounded multiway
join path. The executor materializes it once after checking eligibility.
A second equality between the same two inputs can narrow a bucket before
the row budget is charged. Null keys retain the conservative fallback
within the materialized plan. The consumer rechecks the full filter in
source order. Other derived positions and larger joins are unchanged.

Run in the Nix shell

```sh
cargo build --bin squeal
python3 tests/vector_expansion.py && python3 tests/comma_joins.py && python3 tests/cross_join.py && python3 tests/mixed_joins.py
make lint
```

PostgreSQL 18.7 matched 14 vector, 37 comma join, 14 cross join and
13 mixed join observations. The duplicate first key test would produce
25,600 pairs without the second equality. Both remaining index queries
in opr_sanity ran past the join limit. Further differences involved
polymorphic coercion and an absent operator class.
