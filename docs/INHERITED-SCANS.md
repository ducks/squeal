# Explicit inheritance scans

Slice 374 adds PostgreSQL's explicit descendant marker to SELECT sources.
`FROM parent*` uses the same bounded [inheritance scan](INHERITANCE.md)
as `FROM parent`. Each reachable descendant contributes once, even when
two paths reach it. `ONLY parent` and `ONLY (parent)` scan the parent
alone. The TABLE shorthand accepts the same inheritance markers.

Postfix `ISNULL` and `NOTNULL` use the existing semantics of `IS NULL`
and `IS NOT NULL` at the same precedence. This covers the inherited
name-column predicates in the pinned create_misc regression.

## Evidence

With the unmodified PostgreSQL 18.7 source and reference installation
under `.cache/reference`, run the following command.

```sh
TMPDIR=/tmp nix-shell --run 'cargo fmt && cargo build --bin squeal && python3 tests/inherited_scans.py && python3 tests/inheritance.py'
```

The focused comparison executes each of the first 70 statements of
create_misc.sql through the grouped sum. These create a six-table
inheritance graph, insert 50 rows, analyze the tables and run eight
SELECTs. The checks compare field names, type OIDs, modifiers, ordered
wire row payloads, notice messages and command tags. Sixteen additional
checks cover schema qualification, aliases, joins, TABLE shorthand,
postfix predicates, missing columns and invalid syntax. Error cases
compare SQLSTATE.

All 86 focused observations matched PostgreSQL. The existing inheritance
suite matched 46 observations and 20 additional checks after restart.

## Limits

This slice changes SELECT syntax. Inherited schema mutations and the
pg_class query after those mutations require separate validation.
Focused comparisons exclude relation-origin OIDs and do not establish
a complete create_misc.sql regression pass.
