# Text LIST partition keys

A LIST partition can use one text column or `lower(column)`. With the
pinned C locale, lower folds ASCII letters. For example, a key of
`lower(tag)` routes both 'Red' and 'RED' to a bound of 'red'. The row
keeps its original spelling. Bounds can contain multiple text constants
and NULL. A default partition receives values outside all explicit sets.

Each direct INSERT checks the named partition and its ancestor.
A second level may use an integer range or a plain text list. Adding a
bound checks the rows of the existing default partition, including its
children. Recovery validates the saved text bounds and row membership.

## Verification

Run from the repository root inside the Nix shell.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/partition_expression.py
python3 tests/list_remainder.py
python3 tests/partition_layout.py
python3 tests/partition_tree.py
make lint
```

The focused comparison matched 76 observations against PostgreSQL
18.7. It checked rows, field names and types, and SQLSTATEs, including
overlap, rejected batches, rollback, restart and direct leaf failures.
The existing remainder, reordered layout and partition tree checks
matched 27, 29 and 53 observations respectively. Lint passed.

## Limits

The grammar covers a single unqualified text column and the direct
lower function call on that column. Other text expressions, explicit
collations, text ATTACH bounds and deeper partition trees remain
outside the supported subset. The focused checks do not qualify the
entire PostgreSQL 18.7 insert file.
