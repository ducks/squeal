# Membership of row constructors

Row membership uses balanced Boolean combinations of field
comparisons. The planner omits an all-null alternative only in
filter context, where unknown and false both reject the row.
Projection and NOT IN evaluation retain the unknown result.

Both WAL layouts matched 14 row membership and 25 composite OR
observations against PostgreSQL 18.7. Expansion is limited to 256
field comparisons and simple left operands.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/row_filter_membership.py
python3 tests/composite_or.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
