# Bounded multi-table joins

For three to eight plain tables whose product exceeds the row limit,
probe leading integer equalities with non-null inputs. Start with the
smallest table and prefer connected tables at each step. Keep only row
positions until the final projection into source order. The consumer
rechecks the complete filter. Each stage retains the 10,000 candidate
limit and the final materialization retains the 32 MiB budget.

This is a greedy choice. Large duplicate buckets or disconnected
components can still exceed the limit. No key moves past a potentially
fallible predicate. Expressions with nullable operands are excluded from
probing to preserve evaluation of UNKNOWN AND a residual expression.

Run in nix-shell

```sh
cargo fmt && cargo build --bin squeal
python3 tests/comma_joins.py && python3 tests/cross_join.py && python3 tests/grouped_joins.py && python3 tests/mixed_joins.py
make lint
```

The suites matched PostgreSQL 18.7 on 31, 14, 20 and 13 observations.
Native checks also verified the budget errors for nullable and fallible
conditions. Running pg_regress on test_setup, expressions and opr_sanity
removed the last three cross join limit errors seen after slice 538.
Catalog differences still fail opr_sanity.
