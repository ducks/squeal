# Composite data in held cursors

Slice 1160 expands fetched copies of direct composite values to the
current descriptor width. The stored cursor snapshot retains the original
values so a rolled-back attribute addition disappears at the next fetch.
A test declared a scrollable holdable cursor, dropped its source table,
rolled back an attribute addition and then appended two attributes.
All 19 observations and 27 existing held cursor checks matched PostgreSQL.
The comparison uses names, type modifiers, SQLSTATE and displayed values.
Database-assigned user type OIDs are local to each database.
Attribute type changes, version warnings and nested composites remain
outside this check.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/cursor_composite.py
python3 tests/held_cursors.py
make lint
```

These checks cover a subset of attribute_version behavior. The full upstream
file remains unqualified.
