# JSON plans for conflict inserts

For a single VALUES row, render ModifyTable with its Result input, the
relation and alias, resolution action, inferred index names and optional
bound filter. JSON strings use serde_json escaping. The output column has
type json. DO NOTHING now preserves the alias. The planner validates RETURNING
through the insertion binder. Multi-row JSON plans and subqueries remain
unsupported.

Ran in nix-shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0.

```sh
cargo fmt && cargo build --bin squeal && python3 tests/conflict_explain.py && python3 tests/conflict_alias.py && python3 tests/row_assignment.py && make lint
```

Matched PostgreSQL 18.7 on 31 plans, 28 alias and 24 assignment checks,
including two indexes, escaped quotes, invalid columns and no inserted rows.
Lint passed.
